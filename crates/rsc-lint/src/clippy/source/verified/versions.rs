//! The pinned `incompatible_msrv`: a path or a method of the standard library that is newer than the minimum Rust
//! version of the package. The pinned rule reads the stability attribute of the definition.

use std::collections::BTreeSet;

use rsc_analysis::{Ty, stability};

use super::*;

/// `minor` and `patch` give the minimum Rust 1.x version of the package.
pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>, (minor, patch): (u32, u32)) {
    // A `clippy::msrv` attribute changes the version inside its item. The check reads none, so it stays silent
    // unless each such attribute states the version of the package.
    let same = format!("#![clippy::msrv = \"1.{minor}");
    let crate_root = exports.facts.files().next().map(|(_, t)| t.root());
    let other = |r: Node<'_>| src(r).matches("clippy::msrv").count() != src(r).matches(same.as_str()).count();
    if minor == u32::MAX || [Some(root), crate_root].into_iter().flatten().any(other) {
        return;
    }
    // The single glob import of the standard library in the file can bind a single name.
    let globs: BTreeSet<&str> = nodes(root, N::Item)
        .filter_map(|i| src(i).strip_prefix("use ")?.strip_suffix("::*;"))
        .filter(|p| ["std::", "core::", "alloc::"].iter().any(|c| p.starts_with(c)))
        .collect();
    let mut report = |span: Span, found: Option<stability::Stable>, constant: bool| {
        let Some(found) = found else { return };
        let since = found.constant.filter(|_| constant).unwrap_or(found.since);
        if u32::from(since) > minor {
            let context = if constant { " in a `const` context" } else { "" };
            out.add(
                "clippy::incompatible_msrv",
                format!(
                    "current MSRV (Minimum Supported Rust Version) is `1.{minor}.{patch}` but this item is stable{context} since `1.{since}.0`"
                ),
                span,
            );
        }
    };
    let skipped = ["use", "mod", "macro_rules", "extern"];
    // An attribute macro, such as `rustversion::since`, can rewrite its item.
    let rewritten = |i: Node<'_>| {
        i.child_nodes().filter(|a| a.kind() == N::Attribute).any(|a| {
            let path = src(a)
                .trim_start_matches(['#', '!', '['])
                .split(['(', '=', ']', ' '])
                .next()
                .unwrap_or_default();
            path.contains("::")
                && !["clippy::", "rustfmt::", "diagnostic::"]
                    .iter()
                    .any(|t| path.starts_with(t))
        })
    };
    let imported = |name: &str| nodes(root, N::Item).any(|i| word(i, "use") && src(i).contains(name));
    let free = |start: usize, name: &str| {
        exports.facts.named(exports.file, start, &[name], false) == Some(rsc_resolve::Named::Free)
    };
    for item in nodes(root, N::Item)
        .filter(|i| exports.item(*i).is_some() && !skipped.iter().any(|w| word(*i, w)) && !rewritten(*i))
    {
        let start = item.range().start;
        let constant = const_context(item);
        let typed = exports.typed(item);
        let trait_of = (word(item, "impl") && word(item, "for"))
            .then(|| child(item, N::Type))
            .flatten();
        // Each nested item is a unit of its own. A pattern, an attribute and a macro argument hold no checked path.
        let mut top = true;
        let walk = item.descendants_pruned(|k| {
            let skip = matches!(k, N::Attribute | N::Visibility | N::Pattern | N::TokenTree) || k == N::Item && !top;
            top = false;
            skip
        });
        for parent in walk.filter(|p| child(*p, N::TokenTree).is_none()) {
            if let (Some(receiver), Some(typed), Some(name)) = (
                parent.method_receiver(),
                typed.as_ref(),
                rsc_analysis::method_name(parent),
            ) && let Some(ty) = typed.ty(receiver)
            {
                let rest = slice(parent, receiver.range().end..parent.range().end);
                if let Some(dot) = rest.find('.')
                    && let Some(after) = rest.get(dot + 1..)
                {
                    let at = receiver.range().end + dot + 1 + after.len() - after.trim_start().len();
                    let found = owners(&ty).iter().find_map(|o| stability::method(o, name));
                    report(at..parent.range().end, found, constant);
                }
            }
            // A path is a type under a type node and a value under an expression node. A bound has no such node.
            let value = match parent.kind() {
                N::Type => false,
                N::Expression
                | N::Postfix
                | N::Binary
                | N::Prefix
                | N::Statement
                | N::Aggregate
                | N::Let
                | N::Condition
                | N::Range
                | N::Block => true,
                _ => continue,
            };
            for path in parent.child_nodes().filter(|c| c.kind() == N::Path) {
                let text = src(path);
                let first_child = first(parent).is_some_and(|f| f.range() == path.range());
                let after = slice(parent, path.range().end..parent.range().end).trim_start();
                // The trait of `impl Trait`, of `dyn Trait` and of an `impl` item is no type for the pinned rule.
                // Neither is the path of a struct literal.
                if (!value && (src(parent).starts_with("impl ") || src(parent).starts_with("dyn ")))
                    || trait_of.is_some_and(|t| t.range() == parent.range())
                    || (parent.kind() == N::Aggregate && first_child && after.starts_with('{'))
                    || (text.contains('<') && !text.ends_with('>'))
                    // The pinned rule skips the types `CStr` and `CString`, which moved but exist since Rust 1.0.
                    || (!value && (text.ends_with("CStr") || text.ends_with("CString")))
                {
                    continue;
                }
                let segments: Vec<&str> = text
                    .split('<')
                    .next()
                    .unwrap_or_default()
                    .split("::")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect();
                let called = parent.kind() == N::Postfix && first_child && after.starts_with('(');
                let found = match (
                    exports.facts.named(exports.file, start, &segments, value),
                    segments.as_slice(),
                ) {
                    // An associated function by the path of its type, such as `std::sync::LazyLock::new`.
                    (Some(rsc_resolve::Named::Foreign(whole)), _) => stability::item(&whole).or_else(|| {
                        let (owner, name) = whole.rsplit_once("::")?;
                        let (_, owner) = owner
                            .split_once("::")
                            .filter(|(k, _)| matches!(*k, "std" | "core" | "alloc"))?;
                        stability::method(owner.rsplit("::").next()?, name)
                    }),
                    // A glob import of the standard library binds a name that no other import names.
                    (Some(rsc_resolve::Named::Glob(true)), [name]) if globs.len() == 1 && !imported(name) => {
                        globs.first().and_then(|g| stability::item(&format!("{g}::{name}")))
                    }
                    // A primitive or a type of the prelude, such as `u32::MAX`, where nothing binds its name.
                    (None, [owner, name]) if free(start, owner) => owners(&Ty::Std(standard_type(owner), Vec::new()))
                        .iter()
                        .find_map(|o| stability::method(o, name)),
                    _ => None,
                };
                report(path.range(), found, called && constant);
            }
        }
    }
}

// A primitive type or a standard type of the prelude by its name.
fn standard_type(name: &str) -> &'static str {
    [
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "str",
        "char", "bool", "String", "Vec", "Option", "Result", "Box",
    ]
    .into_iter()
    .find(|t| *t == name)
    .unwrap_or("")
}

// The implementations whose methods a receiver of this type reaches first, in the order of the method lookup.
fn owners(ty: &Ty) -> Vec<&'static str> {
    match ty.peeled() {
        Ty::Slice(_) => vec!["slice"],
        Ty::Array(..) => vec!["array", "slice"],
        Ty::Std("Vec", _) => vec!["Vec", "slice"],
        Ty::Std("String", _) => vec!["String", "str"],
        Ty::Std(name @ ("u8" | "u16" | "u32" | "u64" | "u128" | "usize"), _) => vec![*name, "uint"],
        Ty::Std(name @ ("i8" | "i16" | "i32" | "i64" | "i128" | "isize"), _) => vec![*name, "int"],
        // The functions of `Box`, `Rc` and `Arc` take the pointer as an argument, so a method call reaches the value.
        Ty::Std(name, _) if !matches!(*name, "" | "Box" | "Rc" | "Arc") => vec![*name],
        _ => Vec::new(),
    }
}
