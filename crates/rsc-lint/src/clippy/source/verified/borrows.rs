use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, patterns: bool) {
    let mut late = Output::default();
    // A method and a function of an inline module have bodies too.
    for (i, top) in units(root) {
        for p in params(i)
            .filter_map(first)
            .filter(|p| src(*p).starts_with("ref ") && !patterns)
        {
            out.add(
                "clippy::toplevel_ref_arg",
                "`ref` directly on a function parameter does not prevent taking ownership of the passed argument. Consider using a reference type instead",
                p.range(),
            );
        }
        if word(i, "const")
            && !function(i)
            && child(i, N::Type).is_some_and(|t| src(t).starts_with("Cell<"))
            && let Some(r) = ident(i)
        {
            out.add(
                "clippy::declare_interior_mutable_const",
                "named constant with interior mutability",
                r,
            );
        }
        if !function(i) {
            continue;
        }
        let Some(b) = child(i, N::Block) else { continue };
        for p in params(i).filter(|_| top) {
            let (Some(k), Some(t)) = (first(p).map(src), child(p, N::Type)) else {
                continue;
            };
            if tail(i).and_then(|n| method(n, "len")).is_some_and(|x| src(x) == k) {
                match src(t) {
                    "String" => {
                        out.add(
                            "clippy::needless_pass_by_value",
                            "this argument is passed by value, but not consumed in the function body",
                            t.range(),
                        )
                        .replace(UNSPECIFIED, "&str");
                    }
                    "&mut String" => late
                        .add(
                            "clippy::needless_pass_by_ref_mut",
                            "this parameter is a mutable reference but is not used mutably",
                            t.range(),
                        )
                        .edit(t.range().start + 1..t.range().start + 5, UNSPECIFIED, ""),
                    _ => {}
                }
            }
            if src(t).starts_with("&[") && !src(b).contains("assert!") {
                let indexes = nodes(b, N::Postfix)
                    .filter(|x| src(*x).starts_with(&format!("{k}[")))
                    .map(|x| x.range())
                    .collect::<Vec<_>>();
                if indexes.len() >= 4 {
                    out.add(
                        "clippy::missing_asserts_for_indexing",
                        "indexing into a slice multiple times without an `assert`",
                        indexes[0].clone(),
                    )
                    .locations = indexes[1..].to_vec();
                }
            }
            if src(t).contains("HashMap<std::cell::Cell<") {
                out.add("clippy::mutable_key_type", "mutable key type", t.range());
            }
        }
        for (_, v) in b.child_nodes().filter_map(binding) {
            if let Some(key) = method(v, "clone")
                && ty(i, src(key)) == Some("String")
                && occurrences(b, src(key)).last() == Some(key.range())
            {
                out.add(
                    "clippy::redundant_clone",
                    "redundant clone",
                    key.range().end..v.range().end,
                )
                .also(key.range())
                .replace(MACHINE, "");
            }
        }
        for n in b.descendants() {
            if n.kind() == N::Binary
                && let Some((dest, v)) = op(n, "=")
                && let Some(from) = method(v, "clone")
                // The pinned rule needs a `Clone` implementation that overrides `clone_from`, such as the one of
                // `String` or `Vec`. A derived one does not (arrow-schema, scc).
                && ty(i, src(dest)).is_some_and(|t| t == "String" || t.starts_with("Vec<"))
            {
                let hit = out.add(
                    "clippy::assigning_clones",
                    "assigning the result of `Clone::clone()` may be inefficient",
                    n.range(),
                );
                // A clone can reuse the old allocation. A later capacity or pointer read could observe that.
                if ty(i, src(dest)) == Some("String")
                    && ty(i, src(from)) == Some("&String")
                    && params(i)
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
            if let Some(v) = method(n, "get")
                && items(root).any(|s| word(s, "const") && name(s) == Some(src(v)) && src(s).contains("Cell<"))
            {
                out.add(
                    "clippy::borrow_interior_mutable_const",
                    "borrow of a named constant with interior mutability",
                    v.range(),
                );
            }
            if n.kind() == N::Expression && src(n).starts_with("vec![std::rc::Rc::new(") && src(n).contains(';') {
                out.add(
                    "clippy::rc_clone_in_vec_init",
                    "initializing a reference-counted pointer in `vec![elem; len]`",
                    n.range(),
                );
            }
            if let Some((p, v)) = binding(n) {
                if child(n, N::Type).is_some_and(|t| src(t) == "&dyn Any")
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
                // The pinned edit moves `mut` to the reference, keeps a declared type and puts an operation in
                // parentheses. Clippy leaves the pattern to `ref_patterns` when that rule is on.
                if let Some(k) = src(p).strip_prefix("ref ")
                    && !patterns
                {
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
            }
            if n.kind() == N::Prefix
                && let Some(k) = src(n).strip_prefix("&[").and_then(|s| s.strip_suffix(".clone()]"))
                && ty(i, k) == Some("&String")
            {
                out.add(
                    "clippy::cloned_ref_to_slice_refs",
                    "unnecessary use of `clone` to create a slice from a reference",
                    n.range(),
                )
                .replace(MACHINE, format!("std::slice::from_ref({k})"));
            }
            if n.kind() == N::Postfix
                && let (Some(path), Some(x)) = (first(n), arg(n))
                && let Some(k) = src(x).strip_prefix('&')
                && ty(i, k) == Some("u32")
                && items(root).any(|f| name(f) == Some(src(path)) && params(f).any(|p| src(p).contains(":impl ")))
            {
                out.add(
                    "clippy::needless_borrows_for_generic_args",
                    "the borrowed expression implements the required traits",
                    x.range(),
                )
                .replace(MACHINE, k.to_owned());
            }
            if let Some((c, body, _)) = branches(n)
                && let Some(p) = child(c, N::Pattern)
                && src(p).starts_with("Some(")
                && let Some(key) = child(p, N::Pattern)
                && src(body).contains(&format!("{}[0]", src(key)))
                // The pinned rule needs a slice or an array. A `Vec` has no slice pattern (bindgen).
                && arg(c).and_then(|v| ty(i, src(v))).is_some_and(|t| {
                    let t = t.trim_start_matches("Option<").trim_start_matches('&').trim_start_matches("mut ");
                    t.starts_with('[')
                })
            {
                out.add(
                    "clippy::index_refutable_slice",
                    "this binding can be a slice pattern to avoid indexing",
                    key.range(),
                );
            }
        }
    }
    out.0.extend(late.0);
}
