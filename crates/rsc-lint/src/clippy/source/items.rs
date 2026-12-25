//! Only a direct child of an implementation, trait or foreign block is an associated or foreign item.

mod imports;
mod signatures;

pub(super) use imports::{SINGLE_COMPONENT_PATH_IMPORTS, direct_imports};
pub(super) use signatures::{INLINE_BOUNDS, RECEIVER, SPLIT_BOUNDS};

use std::{collections::BTreeMap, ops::Range, path::MAIN_SEPARATOR};

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use super::{Change, Passes, SourceMatch};
use crate::attribute::trivia;

pub(super) const BINDINGS: &str = "clippy::just_underscores_and_digits";
pub(super) const STATIC_REFS: &str = "clippy::redundant_static_lifetimes";

#[derive(Debug, Default)]
pub(super) struct Items {
    directory: String,
    // An item's original end delimits the scope of its immediate children in the preorder walk.
    scopes: Vec<(usize, Body)>,
    derived_until: usize,
    singles: BTreeMap<usize, Vec<(Range<usize>, bool)>>,
    // A `mod` item written `pub` holds the file.
    pub(super) public: bool,
}

#[derive(Debug)]
enum Body {
    Associated,
    Foreign,
    Trait,
    Function(usize),
    Module(usize),
    TestModule,
    Other,
}

// The compiler starts an item's span after its attributes. A private field has a zero-width visibility.
fn header(node: SyntaxNode<'_>) -> (Option<SyntaxNode<'_>>, Range<usize>) {
    let mut visibility = None;
    for child in node.children() {
        match child {
            Element::Node(n) if n.kind() == N::Attribute => {}
            Element::Node(n) if n.kind() == N::Visibility => visibility = Some(n),
            Element::Token(k, _) if trivia(k) => {}
            Element::Token(_, range) => return (visibility, range),
            Element::Node(n) => return (visibility, n.range()),
        }
    }
    (visibility, node.range())
}

impl Items {
    pub(super) fn new(directory: &str) -> Self {
        Self {
            directory: directory.to_owned(),
            ..Self::default()
        }
    }

    pub(super) fn visit<'a>(&mut self, item: SyntaxNode<'a>, run: &Passes, emit: &mut impl FnMut(SourceMatch<'a>)) {
        let bytes = item.source();
        let end = item.range().end;
        let (vis, keyword) = header(item);
        let start = vis.map_or(keyword.start, |v| v.range().start);
        while self.scopes.last().is_some_and(|(until, _)| *until <= start) {
            if let Some((_, Body::Module(parent))) = self.scopes.pop() {
                self.directory.truncate(parent);
            }
        }
        let parent = self.scopes.last().map(|(_, body)| body);
        let associated = matches!(parent, Some(Body::Associated | Body::Foreign | Body::Trait));
        let in_trait = matches!(parent, Some(Body::Trait));
        let has = |word: &[u8]| {
            item.children()
                .any(|e| matches!(e, Element::Token(Kind::Keyword, r) if &bytes[r.start..r.end] == word))
        };
        let mut body = Body::Other;
        if run.inline_bounds
            && start >= self.derived_until
            && !associated
            && item
                .child_nodes()
                .take_while(|n| n.kind() == N::Attribute)
                .filter_map(|n| crate::attribute::Meta::cast(n, bytes))
                .any(|a| a.name == b"automatically_derived")
        {
            self.derived_until = end;
        }
        let inline = run.inline_bounds && start >= self.derived_until && !matches!(parent, Some(Body::Foreign));
        if (inline || run.split_bounds || run.receiver) && has(b"fn") {
            signatures::check(item, inline, run.split_bounds, run.receiver, emit);
        }
        if &bytes[keyword.clone()] == b"use" && (run.singles || run.self_imports || run.renames) {
            self.imports(item, start, keyword.end, run, emit);
        }
        match &bytes[keyword.clone()] {
            b"mod" if run.modules && item.text().ends_with(b"}") => {
                body = self.module(item, start, keyword.end, emit);
            }
            b"use" if run.exports && vis.is_some_and(|v| v.text() == b"pub") => {
                emit(
                    SourceMatch::new("clippy::pub_use", start..end, "using `pub use`")
                        .advice("move the exported item to a public module instead"),
                );
            }
            b"trait" => body = Body::Trait,
            b"impl" => body = Body::Associated,
            b"unsafe" | b"extern" | b"default" | b"auto" if item.child_nodes().any(|n| n.kind() == N::Item) => {
                body = if has(b"trait") {
                    Body::Trait
                } else if has(b"impl") {
                    Body::Associated
                } else {
                    Body::Foreign
                };
            }
            b"const" | b"static" if run.static_refs && !associated && !has(b"fn") => {
                static_refs(item, &bytes[keyword.clone()] == b"const", emit);
            }
            _ if run.bindings && !in_trait && has(b"fn") && item.child_nodes().any(|n| n.kind() == N::Block) => {
                body = Body::Function(start);
                for param in item.child_nodes().filter(|n| n.kind() == N::Parameter) {
                    bindings(param, start, emit);
                }
            }
            _ => {}
        }
        if run.visibility
            && let Some(vis) = vis
            && vis.text() != b"pub"
            && !associated
        {
            restricted(vis, emit);
        }
        if run.fields && &bytes[keyword] == b"struct" {
            fields(item, start, emit);
        }
        self.scopes.push((end, body));
    }

    pub(super) fn locals<'a>(&self, stmt: SyntaxNode<'a>, emit: &mut impl FnMut(SourceMatch<'a>)) {
        let scope = self.scopes.iter().rev().find(|(end, _)| *end > stmt.range().start);
        if let Some((_, Body::Function(site))) = scope {
            bindings(stmt, *site, emit);
        }
    }

    fn module<'a>(
        &mut self,
        item: SyntaxNode<'a>,
        start: usize,
        after_mod: usize,
        emit: &mut impl FnMut(SourceMatch<'a>),
    ) -> Body {
        let bytes = item.source();
        let test = item.child_nodes().take_while(|n| n.kind() == N::Attribute).any(|attr| {
            attr.tokens()
                .filter(|(kind, _)| !trivia(*kind))
                .map(|(_, r)| &bytes[r])
                .eq([b"#".as_slice(), b"[", b"cfg", b"(", b"test", b")", b"]"])
        });
        if test || self.scopes.iter().any(|(_, body)| matches!(body, Body::TestModule)) {
            return Body::TestModule;
        }
        let Some((_, name)) = item.tokens().find(|(k, r)| r.start >= after_mod && !trivia(*k)) else {
            return Body::Other;
        };
        let Ok(declaration) = str::from_utf8(&bytes[start..name.end]) else {
            return Body::Other;
        };
        let Ok(ident) = str::from_utf8(&bytes[name]) else {
            return Body::Other;
        };
        let segment = ident.strip_prefix("r#").unwrap_or(ident);
        let path = &mut self.directory;
        let parent = path.len();
        if !path.is_empty() && !path.ends_with(std::path::is_separator) {
            path.push(MAIN_SEPARATOR);
        }
        path.push_str(segment);
        emit(
            SourceMatch::new("clippy::inline_modules", start..item.range().end, "inline module found").advice(format!(
                "move the contents of the module to `{path}.rs` or `{path}{MAIN_SEPARATOR}mod.rs`, and replace this with `{declaration};`"
            )),
        );
        Body::Module(parent)
    }
}

// One form can give the redundancy rule and a spelling preference. A comment in the form blocks the edit.
fn restricted<'a>(vis: SyntaxNode<'a>, emit: &mut impl FnMut(SourceMatch<'a>)) {
    let mut comment = false;
    let words = vis
        .tokens()
        .filter(|(kind, _)| {
            comment |= matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_));
            !trivia(*kind)
        })
        .map(|(_, range)| &vis.source()[range])
        .collect::<Vec<_>>();
    let (long, scope) = match words[..] {
        [b"pub", b"(", b"in", scope, b")"] => (true, scope),
        [b"pub", b"(", scope, b")"] => (false, scope),
        _ => return,
    };
    let (short_form, long_form) = match scope {
        b"self" => ("pub(self)", "pub(in self)"),
        b"super" => ("pub(super)", "pub(in super)"),
        b"crate" => ("pub(crate)", "pub(in crate)"),
        _ => return,
    };
    let mut report = |rule, message, advice, text| {
        let mut hit = SourceMatch::new(rule, vis.range(), message);
        if !comment {
            hit = hit.advice(advice);
            hit.change = Change::Replace(text);
        }
        emit(hit);
    };
    if scope == b"self" {
        let message = if long {
            "unnecessary `pub(in self)`"
        } else {
            "unnecessary `pub(self)`"
        };
        report("clippy::needless_pub_self", message, "remove it", "");
    }
    if long {
        report(
            "clippy::pub_without_shorthand",
            "usage of `pub` with `in`",
            "remove it",
            short_form,
        );
    } else {
        report(
            "clippy::pub_with_shorthand",
            "usage of `pub` without `in`",
            "add it",
            long_form,
        );
    }
}

fn fields<'a>(item: SyntaxNode<'a>, site: usize, emit: &mut impl FnMut(SourceMatch<'a>)) {
    let fields = || item.child_nodes().filter(|n| n.kind() == N::Field).map(header);
    // The first field sets the preference. The first difference gives the only mixed-visibility warning.
    let mut first = None;
    for (vis, head) in fields() {
        let public = vis.is_some_and(|n| n.text() == b"pub");
        if *first.get_or_insert(public) != public {
            let range = vis.map_or(head.start..head.start, |v| v.range());
            let mut hit = SourceMatch::new(
                "clippy::partial_pub_fields",
                range,
                "mixed usage of pub and non-pub fields",
            )
            .advice(if public {
                "consider using private field here"
            } else {
                "consider using public field here"
            });
            hit.site = site;
            emit(hit);
            break;
        }
    }
    for vis in fields().filter_map(|(vis, _)| vis) {
        if vis.text() == b"pub" || vis.tokens().any(|(_, r)| &vis.source()[r] == b"self") {
            continue;
        }
        let mut hit = SourceMatch::new(
            "clippy::field_scoped_visibility_modifiers",
            vis.range(),
            "scoped visibility modifier on a field",
        )
        .advice("consider making the field private and adding a scoped visibility method for it");
        hit.site = site;
        emit(hit);
    }
}

// The function owns this check. Closure arguments and conditional patterns have different roles.
fn bindings<'a>(owner: SyntaxNode<'a>, site: usize, emit: &mut impl FnMut(SourceMatch<'a>)) {
    let Some(pattern) = owner.child_nodes().find(|n| n.kind() == N::Pattern) else {
        return;
    };
    let mut skip = 0;
    for part in pattern.descendants().filter(|n| n.kind() == N::Pattern) {
        if part.range().start < skip {
            continue;
        }
        let mut tokens = part.tokens().filter(|(k, _)| !trivia(*k) && *k != Kind::Keyword);
        let Some((Kind::Ident | Kind::RawIdent, span)) = tokens.next() else {
            continue;
        };
        match tokens.next() {
            Some((Kind::Punct(b'@'), _)) => skip = part.range().end,
            Some(_) => continue,
            None => {}
        }
        let raw = &part.source()[span.clone()];
        let name = raw.strip_prefix(b"r#").unwrap_or(raw);
        if name.len() > 1 && name.iter().all(|b| *b == b'_' || b.is_ascii_digit()) {
            let mut hit = SourceMatch::new(BINDINGS, span, "consider choosing a more descriptive name");
            hit.site = site;
            emit(hit);
        }
    }
}

// Parentheses group one type. Only a tuple or an array exposes its element types here.
fn collection(ty: SyntaxNode<'_>) -> bool {
    ty.text().starts_with(b"[")
        || (ty.text().starts_with(b"(")
            && (ty.child_nodes().next().is_none()
                || ty.children().any(|e| matches!(e, Element::Token(Kind::Punct(b','), _)))))
}

fn static_refs<'a>(item: SyntaxNode<'a>, constant: bool, emit: &mut impl FnMut(SourceMatch<'a>)) {
    let Some(root) = item.child_nodes().find(|n| n.kind() == N::Type) else {
        return;
    };
    let mut skip = 0;
    for ty in root.descendants().filter(|n| n.kind() == N::Type) {
        if ty.range().start < skip {
            continue;
        }
        // Follow references, tuples and arrays. Generic arguments and function types have their own lifetimes.
        if !ty.text().starts_with(b"&") {
            if !collection(ty) {
                skip = ty.range().end;
            }
            continue;
        }
        let mut tokens = ty.tokens().filter(|(kind, _)| !trivia(*kind));
        let Some((Kind::Lifetime, span)) = tokens.nth(1) else {
            continue;
        };
        let Some(target) = ty.child_nodes().find(|n| n.kind() == N::Type) else {
            continue;
        };
        let source = ty.source();
        let path = target
            .child_nodes()
            .any(|n| n.kind() == N::Path && n.range() == target.range());
        if &source[span.clone()] != b"'static" || !(path || collection(target)) {
            continue;
        }
        let message = if constant {
            "constants have by default a `'static` lifetime"
        } else {
            "statics have by default a `'static` lifetime"
        };
        let mut hit = SourceMatch::new(STATIC_REFS, span, message);
        if !source[ty.range().start..target.range().start].contains(&b'/')
            && let Ok(text) = str::from_utf8(target.text())
        {
            let prefix = if tokens.next().is_some_and(|(_, r)| &source[r] == b"mut") {
                "&mut "
            } else {
                "&"
            };
            hit = hit.advice("consider removing `'static`");
            hit.change = Change::Suggest(ty.range(), "MachineApplicable", format!("{prefix}{text}"));
        }
        emit(hit);
    }
}
