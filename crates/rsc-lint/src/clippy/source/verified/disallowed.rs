//! The pinned `disallowed_*` rules: each use of a macro, a method, a type, a field or a name that `clippy.toml` lists.
//! Clippy compares definitions. These rules find a use with the matcher of the workspace rules, and they compare the
//! path that the imports and the types give for it. A use without an exact path gives no finding.

use std::collections::BTreeSet;

use rsc_analysis::Selection;
use rsc_resolve::{Named, Namespace};

use super::*;
use crate::{
    Form,
    check::{imports::leaves, written},
    clippy::config::Disallowed,
};

/// The names that a type with a `Deref` target defines itself, and the path of that target. The analysis gives the
/// methods of the target to the type too.
const OWN: [(&str, &str, &str); 5] = [
    (
        "std::vec::Vec",
        "append as_mut_ptr as_mut_slice as_ptr as_slice capacity clear dedup drain extend_from_slice into_boxed_slice \
         is_empty len pop push remove resize retain split_off swap_remove truncate",
        "slice",
    ),
    (
        "std::string::String",
        "as_bytes as_mut_str as_str capacity clear drain insert_str into_boxed_str into_bytes is_empty len push \
         push_str split_off truncate",
        "str",
    ),
    (
        "std::path::PathBuf",
        "as_path pop push set_extension set_file_name",
        "std::path::Path",
    ),
    ("std::ffi::OsString", "as_os_str truncate", "std::ffi::OsStr"),
    ("std::ffi::CString", "as_c_str", "std::ffi::CStr"),
];

/// The standard traits with an item that `imports::TRAITS` does not have.
const TRAITS: &str = "AddAssign Allocator AsFd AsHandle AsRawFd AsRawHandle AsRawSocket AsSocket Binary BitAnd \
                      BitAndAssign BitOr BitOrAssign BitXor BitXorAssign Concat DivAssign Fn FnMut FnOnce FromRawFd \
                      FromRawHandle FromRawSocket GlobalAlloc Index IndexMut IntoFuture IntoRawFd IntoRawHandle \
                      IntoRawSocket IsTerminal Join LowerExp LowerHex MulAssign Octal Pattern Pointer Product \
                      RangeBounds RemAssign Shl ShlAssign Shr ShrAssign SliceIndex Step SubAssign Sum Termination \
                      ToSocketAddrs Try UpperExp UpperHex Wake";

struct Uses<'a, 'e> {
    /// Each entry with its kind, its rule and its canonical path.
    entries: Vec<(&'static str, &'static str, String, Disallowed<'a>)>,
    cx: Cx<'e>,
    /// The names of the type parameters of the file. Such a name can hide an item of the prelude.
    parameters: BTreeSet<&'a str>,
    /// The crates whose macros `#[macro_use]` brings into scope.
    macros: &'e [&'e str],
}

pub(super) const ROWS: &[Row] = &[Row(&[], Check::File(run))];

fn run<'a>(cx: &Cx<'a>, out: &mut Output) {
    let root = cx.root;
    let config = cx.config;
    placeholders(root, &config.strings("disallowed-names"), out);
    // Without `std`, none of its paths names an item.
    let std = cx.krate.no_std == Some(false);
    let lists = [
        ("macro", "clippy::disallowed_macros", "disallowed-macros"),
        ("method", "clippy::disallowed_methods", "disallowed-methods"),
        ("type", "clippy::disallowed_types", "disallowed-types"),
        ("field", "clippy::disallowed_fields", "disallowed-fields"),
    ];
    let mut entries = Vec::new();
    for (kind, rule, key) in lists {
        let listed = config
            .paths(key)
            .into_iter()
            .filter(|e| std || !e.path.starts_with("std::"));
        entries.extend(listed.map(|e| (kind, rule, canonical(e.path), e)));
    }
    if entries.is_empty() {
        return;
    }
    let uses = Uses {
        entries,
        cx: *cx,
        parameters: nodes(root, N::TypeParameter).map(src).collect(),
        macros: &cx.krate.macro_use,
    };
    for item in nodes(root, N::Item) {
        // A macro call has no facts. Its names resolve as those of an item beside it.
        let known = |i: &Node<'_>| cx.facts(*i).is_some();
        let beside = || {
            items(
                ancestors(root, item)
                    .pop()
                    .filter(|_| child(item, N::TokenTree).is_some())?,
            )
            .find(known)
        };
        if let Some(scope) = Some(item).filter(known).or_else(beside) {
            uses.item(item, scope.range().start, out);
        }
    }
}

// Each binding with a listed name.
fn placeholders(root: Node<'_>, listed: &[&str], out: &mut Output) {
    let mut end = 0;
    for pattern in nodes(root, N::Pattern) {
        // `bound` gave the names of this pattern with those of the pattern around it.
        if pattern.range().start < end {
            continue;
        }
        end = pattern.range().end;
        for (token, _) in bound(pattern) {
            // The driver takes `r#foo` for the output of a macro.
            let name = slice(root, token.clone());
            if listed.contains(&name) {
                out.add(
                    "clippy::disallowed_names",
                    format!("use of a disallowed/placeholder name `{name}`"),
                    token,
                );
            }
        }
    }
}

impl Uses<'_, '_> {
    // Whether an entry of this kind ends in this name. The type of a receiver costs more than this test.
    fn lists(&self, kind: &str, name: &str) -> bool {
        let mut entries = self.entries.iter();
        entries.any(|(k, _, path, _)| *k == kind && path.rsplit("::").next() == Some(name))
    }

    // The last entry for an item wins, as in the map of the driver.
    fn report(&self, kind: &str, paths: &[String], span: Span, out: &mut Output) {
        let mut entries = self.entries.iter().rev();
        let Some((_, rule, _, entry)) = entries.find(|(k, _, path, _)| *k == kind && paths.contains(path)) else {
            return;
        };
        let report = out.add(rule, format!("use of a disallowed {kind} `{}`", entry.path), span);
        let reason = entry.reason.map(|r| r.to_owned().into());
        if let Some(new) = entry.replacement {
            report.replace(MACHINE, new.to_owned());
            report.finding.advice = Some(("help", reason.unwrap_or_else(|| "use".into())));
        } else {
            report.finding.advice = reason.map(|r| ("note", r));
        }
    }

    // Report each use in an item, without the items inside it. Its names resolve as in the item at `scope`.
    fn item(&self, item: Node<'_>, scope: usize, out: &mut Output) {
        let Cx { krate, file, .. } = self.cx;
        let typed = self.cx.typed(item);
        // Only the typed view knows the names of a block with items.
        if typed.is_none() && child(item, N::Block).is_some() && nodes(item, N::Item).nth(1).is_some() {
            return;
        }
        let prelude = |name: &str| {
            let path = prelude(name).filter(|_| !self.parameters.contains(name));
            // The path of a primitive type is its name.
            let path = path.map(|p| if p.contains("::") { format!("std::{p}") } else { p });
            path.into_iter().collect::<Vec<_>>()
        };
        let macros = |name: &str| match self.macros {
            _ if krate.types.defines_macro(name) => Vec::new(),
            [] => vec![format!("std::{name}")],
            crates => crates.iter().map(|c| format!("{c}::{name}")).collect(),
        };
        // The canonical paths that a written path can have.
        let paths = |at: usize, names: &[&str], space: Namespace| -> Vec<String> {
            let named = |names: &[&str], value| match typed {
                Some(typed) => typed.named(at, names, value),
                None => krate.facts.named(file, scope, names, value),
            };
            let Some((head, rest)) = names.split_first() else {
                return Vec::new();
            };
            // The path of a name that nothing binds.
            let free = |name: &str| {
                if space == Namespace::Macro {
                    macros(name)
                } else {
                    prelude(name)
                }
            };
            let value = space == Namespace::Value;
            let (heads, rest) = match (named(names, value), named(&[head], value && rest.is_empty())) {
                (Some(Named::Foreign(whole)), _) => (vec![whole], &[][..]),
                (_, Some(Named::Free)) => (free(head), rest),
                // A module or a type of the crate hides no macro.
                (_, Some(Named::Local(..))) if space == Namespace::Macro && rest.is_empty() => (free(head), rest),
                (_, Some(Named::Glob(standard))) => {
                    let mut all: Vec<_> = krate
                        .facts
                        .globs(file, scope)
                        .map(|glob| format!("{glob}::{head}"))
                        .collect();
                    // `std::fmt` and `std::io` give another `Result`.
                    if standard && *head != "Result" {
                        all.extend(free(head));
                    }
                    (all, rest)
                }
                _ => return Vec::new(),
            };
            let whole = heads
                .into_iter()
                .map(|h| rest.iter().fold(h, |all, name| format!("{all}::{name}")));
            whole.map(|w| canonical(&w)).collect()
        };
        if word(item, "use") {
            // rustc keeps no item for a glob or for a leaf of a group.
            if let [(words, _, _)] = &*leaves(item, item.source())
                && !word(item, "{")
                && !word(item, "*")
            {
                let words: Vec<_> = words.iter().filter_map(|w| str::from_utf8(w).ok()).collect();
                self.report("type", &paths(scope, &words, Namespace::Type), declared(item), out);
            }
            return;
        }
        // The trait of an implementation is no use for the driver.
        let header = child(item, N::Type).filter(|_| word(item, "impl") && word(item, "for"));
        let (mut top, mut words, mut callee) = (true, Vec::new(), None);
        for n in item.descendants_pruned(|k| {
            matches!(k, N::Attribute | N::Visibility) || k == N::Item && !std::mem::take(&mut top)
        }) {
            match written(n, n.source(), &mut words) {
                Some((Form::Macro, path)) => {
                    let names: Vec<_> = words.iter().filter_map(|w| str::from_utf8(w).ok()).collect();
                    let end = child(n, N::TokenTree).map_or(path.end, |t| t.range().end);
                    self.report(
                        "macro",
                        &paths(path.start, &names, Namespace::Macro),
                        path.start..end,
                        out,
                    );
                    continue;
                }
                Some((Form::Method, name)) => {
                    callee = first(n).map(|member| member.range());
                    let called = symbol(slice(n, name.clone()));
                    let typed = typed.filter(|_| self.lists("method", called));
                    let own = typed
                        .zip(n.method_receiver())
                        .and_then(|(t, r)| t.method(&t.ty(r)?, called));
                    self.report("method", own.and_then(|o| selected(&o, called)).as_slice(), name, out);
                }
                _ => {}
            }
            // The member access of a method call is no field.
            if n.kind() == N::Postfix
                && callee != Some(n.range())
                && let (Some(receiver), Some(field)) = (first(n), ident(n))
                && self.lists("field", slice(n, field.clone()))
                && let Some(own) = typed.and_then(|t| t.ty(receiver)?.peeled().path())
            {
                self.report("field", &[format!("{own}::{}", slice(n, field.clone()))], field, out);
            }
            for path in n.child_nodes().filter(|c| c.kind() == N::Path) {
                let names = segments(path);
                let (at, whole) = (
                    path.range().start,
                    names.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
                );
                if n.kind() == N::Pattern {
                    let own = paths(at, &whole, Namespace::Type);
                    for field in n.child_nodes().filter(|f| f.kind() == N::PatternField) {
                        let name = field.tokens().find(|(k, _)| matches!(k, Kind::Ident | Kind::RawIdent));
                        let name = name.map_or("", |(_, r)| symbol(slice(n, r)));
                        let fields: Vec<_> = own.iter().map(|own| format!("{own}::{name}")).collect();
                        self.report("field", &fields, field.range(), out);
                    }
                }
                let Some(value) = position(n, path).filter(|_| header.is_none_or(|h| h.range() != n.range())) else {
                    continue;
                };
                if !value {
                    self.report("type", &paths(at, &whole, Namespace::Type), path.range(), out);
                    continue;
                }
                let local = typed.is_none_or(|t| t.locals().at(at).is_some());
                if whole.len() > 1 || !local {
                    let found = paths(at, &whole, Namespace::Value).into_iter().map(provided);
                    self.report("method", &found.collect::<Vec<_>>(), path.range(), out);
                }
                // The type before an associated function or constant is a type for the driver. A trait or the enum of
                // a variant is none, and only the names of the standard library tell them apart.
                if let ([.., (_, end), _], [owner @ .., last]) = (&*names, &*whole) {
                    let function = last.starts_with(|c: char| c.is_lowercase() || c == '_');
                    let constant = last.len() > 2 && !last.contains(char::is_lowercase);
                    let mut found = paths(at, owner, Namespace::Type);
                    found.retain(|p| (function || constant) && standard(p));
                    self.report("type", &found, at..*end, out);
                }
            }
        }
    }
}

// Whether a path in a node names a value. A path that is no type and no value for the driver gives none.
fn position(n: Node<'_>, path: Node<'_>) -> Option<bool> {
    match n.kind() {
        N::Type | N::Generics | N::Where => Some(false),
        N::Item => Some(!word(n, "trait") && !word(n, "type")),
        // The path of a struct expression.
        N::Aggregate if src(n).starts_with(src(path)) && word(n, "{") => None,
        N::Expression
        | N::Postfix
        | N::Binary
        | N::Prefix
        | N::Statement
        | N::Aggregate
        | N::Let
        | N::Condition
        | N::Range
        | N::Block
        | N::TokenTree => Some(true),
        _ => None,
    }
}

// The names of a path, each with its end after its generic arguments. A path with `<T as Trait>` has none.
fn segments(path: Node<'_>) -> Vec<(&str, usize)> {
    let mut names: Vec<(&str, usize)> = Vec::new();
    for c in path.children() {
        match c {
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => {
                names.push((symbol(slice(path, r.clone())), r.end));
            }
            Element::Token(..) => {}
            Element::Node(arguments) => match names.last_mut() {
                Some((_, end)) => *end = arguments.range().end,
                None => return names,
            },
        }
    }
    names
}

// One spelling for the paths of one definition. `std` exports the items of `core` and `alloc`, but it has a `panic!` of
// its own. A module such as `hash_map` holds the collection that `collections` exports.
fn canonical(path: &str) -> String {
    let mut names: Vec<&str> = path.split("::").collect();
    if let [root @ ("core" | "alloc"), rest @ ..] = &mut *names
        && !matches!(rest, ["panic"] | ["panic", "PanicInfo"])
    {
        *root = "std";
    }
    if let ["std", "collections", module, name, ..] = *names
        && module.replace('_', "") == name.to_lowercase()
    {
        names.remove(2);
    }
    names.join("::")
}

// Whether a path names a type of the language or of the standard library.
fn standard(path: &str) -> bool {
    let Some((root, _)) = path.split_once("::") else {
        return true;
    };
    let name = path.rsplit("::").next().unwrap_or(path);
    let listed = imports::TRAITS.contains(&name) || TRAITS.split(' ').any(|t| t == name);
    root == "std" && !listed && !name.ends_with("Ext") && path != "std::error::Error"
}

// The standard trait that alone gives a function with this name to the standard types.
fn provider(name: &str) -> Option<&'static str> {
    Some(match name {
        "clone" => "std::clone::Clone",
        "default" => "std::default::Default",
        "extend" => "std::iter::Extend",
        "from" => "std::convert::From",
        "from_iter" => "std::iter::FromIterator",
        "from_str" => "std::str::FromStr",
        "into_iter" => "std::iter::IntoIterator",
        "to_owned" => "std::borrow::ToOwned",
        "to_string" => "std::string::ToString",
        "try_from" => "std::convert::TryFrom",
        _ => return None,
    })
}

// The path of a function of a standard type. `String::from` is a function of `From`.
fn provided(path: String) -> String {
    match path.rsplit_once("::") {
        Some((owner, name)) if standard(owner) => provider(name).map(|t| format!("{t}::{name}")).unwrap_or(path),
        _ => path,
    }
}

// The path of the method that the analysis selects on a standard type.
fn selected(method: &Selection, name: &str) -> Option<String> {
    let owner = if method.inherent {
        let own = method.own.path()?;
        let deref = OWN
            .iter()
            .find(|(path, names, _)| own == *path && !names.split(' ').any(|n| n == name));
        deref.map_or(own, |(.., target)| (*target).to_owned())
    } else {
        let iterator = method.own.items().is_some();
        let provider = match name {
            "bytes" => "std::io::Read",
            "lines" => "std::io::BufRead",
            "len" => "std::iter::ExactSizeIterator",
            "next_back" | "nth_back" | "rfind" => "std::iter::DoubleEndedIterator",
            "next_if" | "next_if_eq" | "peek" | "peek_mut" => "std::iter::Peekable",
            "clamp" | "max" | "min" if !iterator => "std::cmp::Ord",
            _ => provider(name).or_else(|| iterator.then_some("std::iter::Iterator"))?,
        };
        method.own.path()?;
        provider.to_owned()
    };
    Some(format!("{owner}::{name}"))
}
