use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for i in nodes(root, N::Item) {
        if let Some(g) = child(i, N::Generics) {
            if function(i) {
                lifetime(i, g, out);
                bounds(i, g, out);
            } else if word(i, "impl")
                && let Some(t) = child(i, N::Type)
                && let Some((key, _)) = src(t).split_once('<')
                && let Some(decl) = items(root)
                    .find(|s| name(*s) == Some(key))
                    .and_then(|s| child(s, N::Generics))
            {
                let order = src(decl).trim_matches(['<', '>']).split(',').collect::<Vec<_>>();
                for (idx, n) in nodes(t, N::Type).skip(1).enumerate() {
                    let v = src(n);
                    if order.contains(&v) && order.get(idx) != Some(&v) {
                        out.add("clippy::mismatching_type_param_order",format!("`{key}` has a similarly named generic type parameter `{v}` in its declaration, but in a different order"),n.range());
                    }
                }
            }
        }
        if function(i)
            && let Some(t) = child(i, N::Type)
        {
            if src(t) == "&str" && tail(i).is_some_and(|x| x.kind() == N::Literal && src(x).starts_with('"')) {
                out.add(
                    "clippy::unnecessary_literal_bound",
                    "returning a `str` unnecessarily tied to the lifetime of arguments",
                    t.range(),
                )
                .replace(MACHINE, "&'static str");
            }
            if let Some(bound) = src(t)
                .strip_prefix("impl ")
                .and_then(|s| s.strip_suffix(" + ExactSizeIterator"))
                && let Some(generics) = bound.strip_prefix("Iterator")
                && generics.starts_with("<Item=")
                && let Some(r) = sub(t, bound)
            {
                out.add(
                    "clippy::implied_bounds_in_impls",
                    "this bound is already specified as the supertrait of `ExactSizeIterator`",
                    r.clone(),
                )
                .parts(
                    MACHINE,
                    vec![(r.start..r.end + 3, String::new()), (end_of(t), generics.into())],
                );
            }
        }
    }
}
fn lifetime(i: Node<'_>, g: Node<'_>, out: &mut Output) {
    let names: Vec<_> = g.child_nodes().filter(|n| n.kind() == N::LifetimeParameter).collect();
    if names.is_empty() || names.len() != g.child_nodes().count() {
        return;
    }
    let mut spans = names.iter().map(|n| n.range()).collect::<Vec<_>>();
    let mut uses = Vec::new();
    for n in &names {
        let id = src(*n);
        let references = occurrences(i, id);
        let count = params(i).flat_map(|p| occurrences(p, id)).take(2).count();
        if count != 1 {
            if count == 0 && references.take(2).count() == 1 {
                out.add(
                    "clippy::extra_unused_lifetimes",
                    "this lifetime isn't used in the function definition",
                    n.range(),
                );
            }
            return;
        }
        uses.extend(references.skip(1));
    }
    // The pinned rule keeps a lifetime that elision cannot replace: a lifetime of the enclosing item in the
    // signature, a lifetime of the function inside `impl`, `dyn` or `fn(..)`, in a `where` clause or in the body.
    let ids: Vec<_> = names.iter().map(|n| src(*n)).collect();
    let sig = signature(i);
    let uses_own = |n: Node<'_>| ids.iter().any(|id| occurrences(n, id).next().is_some());
    if i.tokens().any(|(k, r)| {
        matches!(k, Kind::Lifetime)
            && sig.contains(&r.start)
            && !matches!(slice(i, r.clone()), "'static" | "'_")
            && !ids.contains(&slice(i, r))
    }) || nodes(i, N::Type).any(|t| {
        sig.contains(&t.range().start)
            && ["impl ", "dyn ", "fn(", "unsafe ", "extern "]
                .iter()
                .any(|k| src(t).starts_with(k))
            && uses_own(t)
    }) || child(i, N::Where).is_some_and(|w| w.tokens().any(|(k, _)| matches!(k, Kind::Lifetime)))
        || child(i, N::Block).is_some_and(uses_own)
    {
        return;
    }
    uses.sort_by_key(|s| s.start);
    if uses.len() > names.len() && params(i).count() != 1 {
        return;
    }
    let mut edits = vec![(g.range(), String::new())];
    let mut named = false;
    for r in uses {
        spans.push(r.clone());
        let previous = r.start.checked_sub(1).and_then(|pos| i.source().get(pos));
        if previous == Some(&b'&') && i.source().get(r.end) == Some(&b' ') {
            edits.push((r.start..r.end + 1, String::new()));
        } else if previous == Some(&b'<') {
            named = true;
            edits.push((r, "'_".into()));
        } else {
            return;
        }
    }
    let list = names.iter().map(|n| src(*n)).collect::<Vec<_>>().join(", ");
    let hit = out.add(
        if named {
            "clippy::elidable_lifetime_names"
        } else {
            "clippy::needless_lifetimes"
        },
        format!("the following explicit lifetimes could be elided: {list}"),
        spans.remove(0),
    );
    hit.locations = spans;
    hit.parts(MACHINE, edits);
}
fn bounds(i: Node<'_>, g: Node<'_>, out: &mut Output) {
    let Some(param) = child(g, N::TypeParameter) else {
        return;
    };
    let key = src(param);
    if !src(g).contains(':') && single_use(i, key).is_some() && tail(i).is_some() {
        out.add(
            "clippy::extra_unused_type_parameters",
            format!("type parameter `{key}` goes unused in function definition"),
            g.range(),
        )
        .replace(REVIEW, "");
    }
    let Some((_, bounds)) = src(g).trim_matches(['<', '>']).split_once(':') else {
        return;
    };
    if let Some(w) = child(i, N::Where) {
        for v in src(w).trim_start_matches("where ").split(',').map(str::trim) {
            if v.strip_prefix(key).is_some_and(|s| s.starts_with(':'))
                && let Some(r) = sub(w, v)
            {
                out.add(
                    "clippy::type_repetition_in_bounds",
                    format!("type `{key}` has already been used as a bound predicate"),
                    r,
                );
            }
        }
    }
    if let (Some(r), Some(copy), Some(edit)) = (sub(g, "?Sized"), token(g, "Copy"), sub(g, " + ?Sized")) {
        out.add(
            "clippy::needless_maybe_sized",
            "`?Sized` bound is ignored because of a `Sized` requirement",
            r,
        )
        .also(copy)
        .edit(edit, REVIEW, "");
    }
    let mut seen = Vec::new();
    let mut duplicate = false;
    for bound in bounds.split('+').map(str::trim) {
        if seen.contains(&bound) {
            duplicate = true
        } else {
            seen.push(bound);
        }
    }
    if duplicate && let Some(r) = sub(g, bounds) {
        out.add(
            "clippy::trait_duplication_in_bounds",
            "these bounds contain repeated elements",
            r,
        )
        .replace(MACHINE, seen.join(" + "));
    }
}
