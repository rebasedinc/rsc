//! The pinned `incompatible_msrv`: a path or a method of the standard library that is newer than the minimum Rust
//! version of the package. The pinned rule reads the stability attribute of the definition.

use std::collections::BTreeSet;

use rsc_analysis::{Ty, stability};
use rsc_resolve::Named;

use super::*;

const RULE: &str = "clippy::incompatible_msrv";

pub(super) const ROWS: &[Row] = &[
    Row("incompatible_msrv", Check::Node(&[Form::Path], path)),
    Row("incompatible_msrv", Check::Body(&[Form::Method], call)),
];

fn report(cx: &Cx<'_>, span: Span, found: Option<stability::Stable>, constant: bool, out: &mut Output) {
    let Some((found, item)) = found.zip(cx.item) else {
        return;
    };
    let since = found.constant.filter(|_| constant).unwrap_or(found.since);
    // An attribute macro, such as `rustversion::since`, can rewrite its item.
    let rewritten = || {
        let mut attributes = item.child_nodes().filter(|a| a.kind() == N::Attribute);
        attributes.any(|a| gaps::path(a).is_some_and(gaps::external))
    };
    if u32::from(since) > cx.minor && cx.facts(item).is_some() && !rewritten() {
        let context = if constant { " in a `const` context" } else { "" };
        let (minor, patch) = cx.krate.files[cx.file].scopes.at(span.start);
        out.add(
            RULE,
            format!(
                "current MSRV (Minimum Supported Rust Version) is `1.{minor}.{patch}` but this item is stable{context} since `1.{since}.0`"
            ),
            span,
        );
    }
}

fn call<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if body.minor != u32::MAX
        && let (Some(receiver), Some(name)) = (n.method_receiver(), method_name(n))
        && let Some(ty) = body.typed.ty(receiver)
    {
        let rest = slice(n, receiver.range().end..n.range().end);
        if let Some(after) = rest.find('.').and_then(|dot| rest.get(dot + 1..)) {
            let found = owners(&ty).iter().find_map(|o| stability::method(o, name));
            let at = n.range().end - after.trim_start().len();
            report(body, at..n.range().end, found, const_context(body.function), out);
        }
    }
}

fn path<'a>(cx: &Cx<'a>, path: Node<'a>, out: &mut Output) {
    let Some(item) = cx.item.filter(|_| cx.minor != u32::MAX) else {
        return;
    };
    let Some(parent) = cx.parents(path).next() else { return };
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
        _ => return,
    };
    let text = src(path);
    let segments: Vec<&str> = text
        .split('<')
        .next()
        .unwrap_or_default()
        .split("::")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let named = |path: &[&str], value| cx.krate.facts.named(cx.file, item.range().start, path, value);
    let find = || match (named(&segments, value), segments.as_slice()) {
        // An associated function by the path of its type, such as `std::sync::LazyLock::new`.
        (Some(Named::Foreign(whole)), _) => stability::item(&whole).or_else(|| {
            let (owner, name) = whole.rsplit_once("::")?;
            let (_, owner) = owner
                .split_once("::")
                .filter(|(k, _)| matches!(*k, "std" | "core" | "alloc"))?;
            stability::method(owner.rsplit("::").next()?, name)
        }),
        // The single glob import of the standard library binds a name that no other import names.
        (Some(Named::Glob(true)), [name]) => {
            let uses = &cx.krate.files[cx.file].uses;
            let globs: BTreeSet<&str> = uses
                .iter()
                .filter_map(|u| src(*u).strip_prefix("use ")?.strip_suffix("::*;"))
                .filter(|p| ["std::", "core::", "alloc::"].iter().any(|c| p.starts_with(c)))
                .collect();
            let glob = globs.first().filter(|_| globs.len() == 1)?;
            let imported = uses.iter().any(|u| src(*u).contains(name));
            stability::item(&format!("{glob}::{name}")).filter(|_| !imported)
        }
        // A primitive or a type of the prelude, such as `u32::MAX`, where nothing binds its name.
        (None, [owner, name]) if named(&[owner], false) == Some(Named::Free) => {
            owners(&Ty::Std(standard_type(owner), Vec::new()))
                .iter()
                .find_map(|o| stability::method(o, name))
        }
        _ => None,
    };
    let found = find();
    let first_child = first(parent).is_some_and(|f| f.range() == path.range());
    let after = slice(parent, path.range().end..parent.range().end).trim_start();
    if found.is_none()
        || word(item, "extern")
        || child(parent, N::TokenTree).is_some()
        // The trait of `impl Trait`, of `dyn Trait` and of an `impl` item is no type for the pinned rule. Neither is the
        // path of a struct literal.
        || (!value && (src(parent).starts_with("impl ") || src(parent).starts_with("dyn ")))
        || (!value && word(item, "for") && child(item, N::Type).is_some_and(|t| t.range() == parent.range()))
        || (parent.kind() == N::Aggregate && first_child && after.starts_with('{'))
        || (text.contains('<') && !text.ends_with('>'))
        // The pinned rule skips the types `CStr` and `CString`, which moved but exist since Rust 1.0.
        || (!value && (text.ends_with("CStr") || text.ends_with("CString")))
    {
        return;
    }
    // A pattern and an attribute hold no checked path.
    let mut around = cx.parents(path).take_while(|p| p.range() != item.range());
    if !around.any(|p| matches!(p.kind(), N::Attribute | N::Visibility | N::Pattern)) {
        let called = parent.kind() == N::Postfix && first_child && after.starts_with('(');
        report(cx, path.range(), found, called && const_context(item), out);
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
