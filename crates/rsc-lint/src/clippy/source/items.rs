//! Only a direct child of an implementation, trait or foreign block is an associated or foreign item.

mod imports;

pub use imports::{SINGLE_COMPONENT_PATH_IMPORTS, import_deletions};

use std::{collections::BTreeMap, ops::Range, path::MAIN_SEPARATOR};

use rsc_syntax::{Element, NodeKind as N, SyntaxNode};

use super::{Change, Passes, SourceMatch};
use crate::{attribute::trivia, clippy::visibility::restricted};

#[derive(Debug, Default)]
pub(super) struct Items {
    directory: String,
    // An item's original end delimits the scope of its immediate children in the preorder walk.
    scopes: Vec<(usize, Body)>,
    singles: BTreeMap<usize, Vec<(Range<usize>, bool)>>,
}

#[derive(Debug)]
enum Body {
    Associated,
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
        let mut body = Body::Other;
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
            b"impl" | b"trait" => body = Body::Associated,
            b"unsafe" | b"extern" | b"default" | b"auto" if item.child_nodes().any(|n| n.kind() == N::Item) => {
                body = Body::Associated;
            }
            _ => {}
        }
        if run.visibility
            && let Some(vis) = vis
            && vis.text() != b"pub"
            && !matches!(self.scopes.last(), Some((_, Body::Associated)))
        {
            restricted(vis, |m| {
                let mut hit = SourceMatch::new(m.rule, m.range, m.message);
                if let Some((_, text)) = m.suggestion {
                    hit = hit.advice(if m.rule == "clippy::pub_with_shorthand" {
                        "add it"
                    } else {
                        "remove it"
                    });
                    hit.change = Change::Replace(text);
                }
                emit(hit);
            });
        }
        if run.fields && &bytes[keyword] == b"struct" {
            fields(item, start, emit);
        }
        self.scopes.push((end, body));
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
        emit(SourceMatch::new("clippy::inline_modules", start..item.range().end, "inline module found")
            .advice(format!("move the contents of the module to `{path}.rs` or `{path}{MAIN_SEPARATOR}mod.rs`, and replace this with `{declaration};`")));
        Body::Module(parent)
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
