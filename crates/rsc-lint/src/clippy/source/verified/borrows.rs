use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        &["clippy::toplevel_ref_arg"],
        Check::Node(&[Form::Parameter, Form::Statement], references),
    ),
    Row(
        &["clippy::declare_interior_mutable_const"],
        Check::Node(&[Form::Const], |_, i, out| {
            if child(i, N::Type).is_some_and(|t| src(t).starts_with("Cell<"))
                && let Some(r) = ident(i)
            {
                out.add(
                    "clippy::declare_interior_mutable_const",
                    "named constant with interior mutability",
                    r,
                );
            }
        }),
    ),
    Row(
        &[
            "clippy::missing_asserts_for_indexing",
            "clippy::mutable_key_type",
            "clippy::needless_pass_by_ref_mut",
            "clippy::needless_pass_by_value",
        ],
        Check::Node(&[Form::Fn], parameters),
    ),
    Row(
        &["clippy::coerce_container_to_any", "clippy::redundant_clone"],
        Check::Node(&[Form::Statement], bound_value),
    ),
    Row(&["clippy::assigning_clones"], Check::Node(&[Form::Binary], assignment)),
    Row(
        &["clippy::borrow_interior_mutable_const"],
        Check::Node(&[Form::Method], |cx, n, out| {
            if let Some(v) = method(n, "get")
                && items(cx.root).any(|s| word(s, "const") && name(s) == Some(src(v)) && src(s).contains("Cell<"))
            {
                out.add(
                    "clippy::borrow_interior_mutable_const",
                    "borrow of a named constant with interior mutability",
                    v.range(),
                );
            }
        }),
    ),
    Row(
        &["clippy::rc_clone_in_vec_init"],
        Check::Node(&[Form::Macro], |_, n, out| {
            if src(n).starts_with("vec![std::rc::Rc::new(") && src(n).contains(';') {
                out.add(
                    "clippy::rc_clone_in_vec_init",
                    "initializing a reference-counted pointer in `vec![elem; len]`",
                    n.range(),
                );
            }
        }),
    ),
    Row(
        &["clippy::cloned_ref_to_slice_refs"],
        Check::Node(&[Form::Prefix], |cx, n, out| {
            if let Some(k) = src(n).strip_prefix("&[").and_then(|s| s.strip_suffix(".clone()]"))
                && cx.inner.is_some_and(|f| ty(f, k) == Some("&String"))
            {
                out.add(
                    "clippy::cloned_ref_to_slice_refs",
                    "unnecessary use of `clone` to create a slice from a reference",
                    n.range(),
                )
                .replace(MACHINE, format!("std::slice::from_ref({k})"));
            }
        }),
    ),
    Row(
        &["clippy::needless_borrows_for_generic_args"],
        Check::Node(&[Form::Call], |cx, n, out| {
            if let (Some(path), Some(x), Some(f)) = (first(n), arg(n), cx.inner)
                && let Some(k) = src(x).strip_prefix('&')
                && ty(f, k) == Some("u32")
                && items(cx.root).any(|f| name(f) == Some(src(path)) && params(f).any(|p| src(p).contains(":impl ")))
            {
                out.add(
                    "clippy::needless_borrows_for_generic_args",
                    "the borrowed expression implements the required traits",
                    x.range(),
                )
                .replace(MACHINE, k.to_owned());
            }
        }),
    ),
    Row(&["clippy::index_refutable_slice"], Check::Node(&[Form::If], indexed)),
];

// The pinned edit moves `mut` to the reference, keeps a declared type and puts an operation in parentheses. Clippy leaves
// the pattern to `ref_patterns` when that rule is on.
fn references<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some((p, k)) = first_pattern(n).and_then(|p| Some((p, src(p).strip_prefix("ref ")?))) else {
        return;
    };
    if cx.on("clippy::ref_patterns", p.range().start) {
        return;
    }
    let Some((_, v)) = binding(n) else {
        // A closure has parameters too.
        if cx.parents(n).next().is_some_and(function) {
            out.add(
                "clippy::toplevel_ref_arg",
                "`ref` directly on a function parameter does not prevent taking ownership of the passed argument. Consider using a reference type instead",
                p.range(),
            );
        }
        return;
    };
    let (key, unique) = k.strip_prefix("mut ").map_or((k, ""), |key| (key, "mut "));
    let typed = child(n, N::Type).map_or_else(String::new, |t| format!(": &{unique}{}", src(t)));
    let value = if matches!(v.kind(), N::Binary | N::Range) || closure(v) {
        format!("({})", src(v))
    } else {
        src(v).to_owned()
    };
    out.add(
        "clippy::toplevel_ref_arg",
        "`ref` on an entire `let` pattern is discouraged, take a reference with `&` instead",
        p.range(),
    )
    .edit(n.range(), MACHINE, format!("let {key}{typed} = &{unique}{value};"));
}

// The pattern of a parameter or of a `let`.
fn first_pattern(n: Node<'_>) -> Option<Node<'_>> {
    if n.kind() == N::Parameter {
        first(n)
    } else {
        binding(n).map(|(p, _)| p)
    }
}

fn parameters<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(b) = child(f, N::Block).filter(|_| cx.item.is_none()) else {
        return;
    };
    let measured = tail(f).and_then(|n| method(n, "len")).map(src);
    for p in params(f) {
        let (Some(k), Some(t)) = (first(p).map(src), child(p, N::Type)) else {
            continue;
        };
        match src(t) {
            "String" if measured == Some(k) => {
                out.add(
                    "clippy::needless_pass_by_value",
                    "this argument is passed by value, but not consumed in the function body",
                    t.range(),
                )
                .replace(UNSPECIFIED, "&str");
            }
            "&mut String" if measured == Some(k) => {
                out.add(
                    "clippy::needless_pass_by_ref_mut",
                    "this parameter is a mutable reference but is not used mutably",
                    t.range(),
                )
                .edit(t.range().start + 1..t.range().start + 5, UNSPECIFIED, "");
            }
            _ => {}
        }
        if src(t).starts_with("&[") && !src(b).contains("assert!") {
            let at = format!("{k}[");
            let mut indexes = nodes(b, N::Postfix).filter(|x| src(*x).starts_with(&at));
            if let Some(first) = indexes.next().filter(|_| indexes.nth(2).is_some()) {
                out.add(
                    "clippy::missing_asserts_for_indexing",
                    "indexing into a slice multiple times without an `assert`",
                    first.range(),
                );
            }
        }
        if src(t).contains("HashMap<std::cell::Cell<") {
            out.add("clippy::mutable_key_type", "mutable key type", t.range());
        }
    }
}

fn bound_value<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let (Some((_, v)), Some((f, b))) = (binding(s), cx.owner(s)) else {
        return;
    };
    if let Some(key) = method(v, "clone")
        && ty(f, src(key)) == Some("String")
        && occurrences(b, src(key)).last() == Some(key.range())
    {
        out.add(
            "clippy::redundant_clone",
            "redundant clone",
            key.range().end..v.range().end,
        )
        .replace(MACHINE, "");
    }
    if child(s, N::Type).is_some_and(|t| src(t) == "&dyn Any")
        && let Some(key) = src(v).strip_prefix('&')
        && b.child_nodes().any(|s| {
            child(s, N::Type).is_some_and(|t| src(t) == "Box<dyn Any>")
                && binding(s).is_some_and(|(x, _)| src(x) == key)
        })
    {
        out.add(
            "clippy::coerce_container_to_any",
            "coercing `&std::boxed::Box<dyn std::any::Any>` to `&dyn Any`",
            v.range(),
        );
    }
}

fn assignment<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((dest, v)) = op(n, "=")
        && let Some(from) = method(v, "clone")
        && let Some(f) = cx.inner
        && let Some(b) = child(f, N::Block)
        // The pinned rule needs a `Clone` implementation that overrides `clone_from`, such as the one of `String` or `Vec`.
        // A derived one does not (arrow-schema, scc).
        && ty(f, src(dest)).is_some_and(|t| t == "String" || t.starts_with("Vec<"))
    {
        let hit = out.add(
            "clippy::assigning_clones",
            "assigning the result of `Clone::clone()` may be inefficient",
            n.range(),
        );
        // A clone can reuse the old allocation. A later capacity or pointer read could observe that.
        if ty(f, src(dest)) == Some("String")
            && ty(f, src(from)) == Some("&String")
            && params(f)
                .filter_map(first)
                .any(|p| src(p).strip_prefix("mut ") == Some(src(dest)))
            && occurrences(b, src(dest))
                .filter(|r| *r != dest.range())
                .eq(nodes(b, N::Postfix)
                    .filter_map(|x| method(x, "clone"))
                    .filter(|receiver| symbol(src(*receiver)) == symbol(src(dest)))
                    .map(|x| x.range()))
        {
            hit.replace(UNSPECIFIED, format!("{}.clone_from({})", src(dest), src(from)));
        }
    }
}

fn indexed<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((c, body, _)) = branches(n)
        && let Some(p) = child(c, N::Pattern)
        && src(p).starts_with("Some(")
        && let Some(key) = child(p, N::Pattern)
        && src(body).contains(&format!("{}[0]", src(key)))
        // The pinned rule needs a slice or an array. A `Vec` has no slice pattern (bindgen).
        && let Some(t) = arg(c).and_then(|v| ty(cx.inner?, src(v)))
        && t.trim_start_matches("Option<").trim_start_matches('&').trim_start_matches("mut ").starts_with('[')
    {
        out.add(
            "clippy::index_refutable_slice",
            "this binding can be a slice pattern to avoid indexing",
            key.range(),
        );
    }
}
