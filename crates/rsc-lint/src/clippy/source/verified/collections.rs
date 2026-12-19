use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for f in functions(root) {
        for n in f.descendants() {
            if let Some((c, b, None)) = branches(n)
                && let Some(call) = inner(b)
            {
                if let Some(test) = arg(c).filter(|_| src(c).starts_with('!'))
                    && let Some(dst) = method(call, "insert")
                    && let Some(key) = arg(call)
                    && arg(test).is_some_and(|k| src(k) == format!("&{}", src(key)))
                {
                    let (r, k) = (src(dst), src(key));
                    if method(test, "contains_key").is_some_and(|v| src(v) == r)
                        && let Some(v) = call.child_nodes().nth(2)
                    {
                        out.add(
                            "clippy::map_entry",
                            "usage of `contains_key` followed by `insert` on a `HashMap`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{r}.entry({k}).or_insert({});", src(v)));
                    } else if method(test, "contains").is_some_and(|v| src(v) == r) {
                        out.add(
                            "clippy::set_contains_or_insert",
                            "usage of `HashSet::insert` after `HashSet::contains`",
                            test.range().start + r.len() + 1..test.range().end,
                        )
                        .also(call.range().start + r.len() + 1..call.range().end);
                    }
                }
                if let Some(v) = method(c, "is_some_and").and_then(|m| method(m, "last"))
                    && let Some(pred) = arg(c)
                    && method(call, "unwrap")
                        .and_then(|m| method(m, "pop"))
                        .is_some_and(|m| src(m) == src(v))
                {
                    out.add(
                        "clippy::manual_pop_if",
                        "manual implementation of `Vec::pop_if`",
                        n.range().start..c.range().end,
                    )
                    .also(call.range())
                    .edit(n.range(), MACHINE, format!("{}.pop_if({});", src(v), src(pred)));
                }
            }
            if n.kind() == N::Binary
                && let Some((x, collect)) = op(n, "=")
                && let Some(filter) = method(collect, "collect")
                && method(filter, "filter")
                    .and_then(|m| method(m, "into_iter"))
                    .is_some_and(|v| src(v) == src(x))
                && let Some(pred) = arg(filter)
                // The pinned rule needs a closure, and a map needs a tuple parameter: `retain` takes the key and the
                // value apart. A reference to a tuple stays (difflib: `|&(element, _)|`).
                && closure(pred)
                && child(pred, N::Parameter).is_some_and(|p| !src(p).starts_with("&("))
            {
                out.add(
                    "clippy::manual_retain",
                    "this expression can be written more simply using `.retain()`",
                    n.range(),
                )
                .replace(MACHINE, format!("{}.retain({})", src(x), src(pred)));
            }
            if n.kind() == N::Expression
                && let Some(key) = src(n)
                    .strip_prefix("assert!(")
                    .and_then(|s| s.strip_suffix(".is_empty())"))
                && let Some(element) = ty(f, key)
                    .and_then(|s| s.strip_prefix("Vec<"))
                    .and_then(|s| s.strip_suffix('>'))
            {
                let i = n.range().start + 6;
                out.add(
                    "clippy::assert_is_empty",
                    "used `assert!` to check that a value is empty",
                    n.range(),
                )
                .parts(
                    MACHINE,
                    vec![
                        (i..i, "_eq".into()),
                        (i + 2..n.range().end - 1, format!("{key}, [] as [{element}; 0]")),
                    ],
                );
            }
            if let Some((p, v)) = binding(n)
                && src(v) == "Vec::new()"
                && let Some(key) = src(p).strip_prefix("mut ")
                && two_uses(f, key).is_some()
                && src(f).contains(&format!("{key}.push("))
            {
                out.add(
                    "clippy::collection_is_never_read",
                    "collection is never read",
                    n.range(),
                );
            }
            if n.kind() == N::Path
                && src(n).starts_with("HashMap::<")
                && let Some(t) = src(n).strip_suffix("::new")
                && t.ends_with(",()>")
            {
                out.add(
                    "clippy::zero_sized_map_values",
                    "map with zero-sized value type",
                    n.range().start..n.range().start + t.len(),
                );
            }
            if direct_call(n, "Vec::from_raw_parts").is_some()
                && let [_, _, len, cap] = n.child_nodes().collect::<Vec<_>>().as_slice()
                && src(*len) == src(*cap)
            {
                out.add(
                    "clippy::same_length_and_capacity",
                    "usage of `Vec::from_raw_parts` with the same expression for length and capacity",
                    n.range(),
                );
            }
            if n.kind() == N::Aggregate
                && let Some(key) = first(n).and_then(first).map(src)
                && let Some(t) = ty(f, key)
            {
                let len = n.child_nodes().count();
                if len > 1
                    && t.ends_with(&format!(";{len}]"))
                    && n.child_nodes()
                        .enumerate()
                        .all(|(i, v)| src(v) == format!("{key}[{i}]"))
                {
                    out.add(
                        "clippy::tuple_array_conversions",
                        "it looks like you're trying to convert an array to a tuple",
                        n.range(),
                    );
                }
            }
        }
    }
}
