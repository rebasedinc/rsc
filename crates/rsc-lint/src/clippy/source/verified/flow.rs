use super::*;
use std::collections::{BTreeMap, btree_map::Entry};

// `unwrap`: `may-panic-functions` of `clippy.toml` names `Option::unwrap`. The pinned rule reads no other source.
pub(super) fn run(root: Node<'_>, out: &mut Output, origins: &[(&str, Span)], single: bool, unwrap: bool) {
    let origin = |key: &str| origins.iter().find(|(s, _)| *s == key).map(|(_, r)| r.clone());
    for i in items(root) {
        if function(i)
            && let (Some(k), Some(b)) = (name(i), child(i, N::Block))
        {
            // A call, not an index of a local with the name of the function (base64).
            if let Some(call) = nodes(b, N::Postfix).find(|x| {
                first(*x).is_some_and(|p| src(p) == k) && src(*x).strip_prefix(k).is_some_and(|t| t.starts_with('('))
            }) {
                let locals = rsc_analysis::Locals::of(i);
                if k == "main"
                    && let Some(p) = first(call)
                {
                    out.add("clippy::main_recursion", "recursing into entrypoint `main`", p.range());
                }
                for p in params(i).filter_map(first) {
                    // Each use of the parameter, also as an inline argument of a format string (arrow-ipc).
                    let mut uses = locals
                        .at(p.range().end)
                        .into_iter()
                        .flat_map(|l| locals.names(l).skip(1));
                    if let (Some(r), None) = (uses.next(), uses.next())
                        && !locals.partial()
                        && call.range().contains(&r.start)
                    {
                        let hit = out
                            .add(
                                "clippy::only_used_in_recursion",
                                "parameter is only used in recursion",
                                p.range(),
                            )
                            .also(r.clone());
                        let new = format!("_{}", src(p));
                        if p.single_token() == Some(Kind::Ident)
                            && !src(p).starts_with('_')
                            && !src(root).contains(&new)
                            && nodes(b, N::TokenTree).next().is_none()
                            && nodes(b, N::Path).any(|path| path.range() == r)
                        {
                            hit.parts(REVIEW, vec![(p.range(), new.clone()), (r, new)]);
                        }
                    }
                }
            } else if !word(i, "const")
                && nodes(b, N::Postfix).next().is_none()
                && nodes(b, N::Expression).next().is_none()
                && params(i).all(|p| child(p, N::Type).is_some_and(|t| matches!(src(t), "i32" | "u32" | "u8")))
            {
                out.add("clippy::missing_const_for_fn", "this could be a `const fn`", i.range())
                    .edit(start_of(i), MACHINE, "const ");
            }
            for n in b.descendants() {
                if n.kind() == N::Expression
                    && let Some(x) = src(n)
                        .strip_prefix("debug_assert!(")
                        .and_then(|s| s.split_once(".is_some()"))
                        .map(|p| p.0)
                    && x.ends_with(".pop()")
                    && let Some(r) = sub(n, x)
                {
                    out.add(
                        "clippy::debug_assert_with_mut_call",
                        "do not call a function with mutable arguments inside of `debug_assert!`",
                        r,
                    );
                }
                if unwrap
                    && let Some(v) = method(n, "unwrap")
                    && ty(i, src(v)).is_some_and(|s| s.starts_with("Option<"))
                    && !src(i).contains("// Panic:")
                {
                    out.add(
                        "clippy::undocumented_may_panic_call",
                        "call to a function that may panic is not documented with a `// Panic:` comment",
                        n.range(),
                    );
                }
                if method(n, "sort_by_key").is_some()
                    && let Some(fun) = arg(n)
                    && let Some(body) = child(fun, N::Block)
                    && src(body).contains("println!(")
                    && let Some(r) = origin("println")
                {
                    out.add(
                        "clippy::unit_return_expecting_ord",
                        "this closure returns the unit type which also implements Ord",
                        fun.range().start..body.range().start,
                    )
                    .also(r);
                }
                if n.kind() == N::Postfix
                    && arg(n).is_some_and(|x| src(x).starts_with("panic!("))
                    && let Some(r) = origin("panic")
                {
                    out.add("clippy::diverging_sub_expression", "sub-expression diverges", r)
                        .included = true;
                }
                if n.kind() == N::Aggregate
                    && let (Some(x), Some(body)) = (first(n), child(n, N::Block))
                    && let Some(write) =
                        nodes(body, N::Binary).find(|w| op(*w, "+=").is_some_and(|(p, _)| src(p) == src(x)))
                {
                    out.add(
                        "clippy::mixed_read_write_in_expression",
                        format!("unsequenced read of `{}`", src(x)),
                        x.range(),
                    )
                    .also(write.range());
                }
            }
        }
        if src(i).starts_with("thread_local!")
            && let Some((_, rhs)) = src(i).split_once('=')
            && let Some(value) = rhs.strip_suffix(";}")
            && value.starts_with("std::cell::Cell::new(")
            && let Some(r) = sub(i, value)
        {
            out.add(
                "clippy::missing_const_for_thread_local",
                "initializer for `thread_local` value can be made `const`",
                r,
            )
            .replace(MACHINE, format!("const {{ {value} }}"));
        }
        if !word(i, "impl") {
            continue;
        }
        let Some(t) = child(i, N::Type) else { continue };
        for m in items(i).filter(|n| function(*n)) {
            // In a trait impl, `self.key(..)` can call an inherent method of the same name.
            if !word(i, "for")
                && let Some(key) = name(m)
                && let Some((a, b)) = two_uses(m, "self")
                && src(m).contains(&format!("self.{key}("))
            {
                out.add(
                    "clippy::self_only_used_in_recursion",
                    "`self` is only used in recursion",
                    a,
                )
                .also(b);
            }
            if word(i, "for") {
                suspicious(src(t), m, out);
            }
            match src(t) {
                "std::fmt::Display" => {
                    for x in nodes(m, N::Expression) {
                        if src(x).starts_with("println!(") {
                            out.add(
                                "clippy::print_in_format_impl",
                                "use of `println!` in `Display` impl",
                                x.range(),
                            );
                        }
                        if src(x).starts_with("write!(")
                            && src(x).ends_with("\"{}\",self)")
                            && let Some(r) = origin("write")
                        {
                            out.add(
                                "clippy::recursive_format_impl",
                                "using `self` as `Display` in `impl Display` will cause infinite recursion",
                                r,
                            )
                            .included = true;
                        }
                    }
                }
                "PartialEq" if name(m) == Some("eq") => {
                    if let Some(v) = tail(m)
                        && let Some((l, r)) = op(v, "==")
                        && src(l) == "self"
                        && params(m).nth(1).and_then(first).is_some_and(|p| src(p) == src(r))
                    {
                        out.add(
                            "clippy::unconditional_recursion",
                            "function cannot return without recursing",
                            m.range(),
                        )
                        .also(v.range());
                    }
                }
                _ => {}
            }
        }
    }
    if single {
        single_calls(root, out);
    }
}

// Index local definitions. Drop a function on its second use, including uses as a function value.
fn single_calls(root: Node<'_>, out: &mut Output) {
    let mut functions = BTreeMap::new();
    for item in items(root).filter(|i| function(*i)) {
        if exported(item).is_none()
            && child(item, N::Block).is_some()
            && let Some(key) = item.children().find_map(|c| match c {
                Element::Token(Kind::Ident | Kind::RawIdent, r) => Some(symbol(slice(item, r))),
                _ => None,
            })
        {
            // Clippy reports the function without its attributes and documentation.
            functions.insert(key, (declared(item), None));
        }
    }
    if functions.is_empty() {
        return;
    }
    let skip = |kind| matches!(kind, N::Type | N::Pattern | N::Attribute | N::TokenTree | N::Generics);
    let paths = root
        .descendants_pruned(skip)
        .filter(|n| !matches!(n.kind(), N::Expression | N::Item) || child(*n, N::TokenTree).is_none())
        .flat_map(Node::child_nodes)
        .filter(|n| n.kind() == N::Path && identifier(*n));
    for path in paths {
        if let Entry::Occupied(mut entry) = functions.entry(symbol(src(path)))
            && entry.get_mut().1.replace(path.range()).is_some()
        {
            entry.remove();
        }
    }
    let start = out.0.len();
    for (def, site) in functions.into_values() {
        if let Some(site) = site {
            out.add("clippy::single_call_fn", "this function is only used once", def)
                .also(site);
        }
    }
    out.0[start..].sort_unstable_by_key(|hit| hit.locations[0].start);
}

// The pinned rule reports the one operator of a method of an operator trait when the operator belongs to another
// trait. It counts each binary operator, each compound assignment, `-` and `!` outside closures.
fn suspicious(path: &str, m: Node<'_>, out: &mut Output) {
    const TRAITS: [(&str, &str); 10] = [
        ("+", "Add"),
        ("-", "Sub"),
        ("*", "Mul"),
        ("/", "Div"),
        ("%", "Rem"),
        ("&", "BitAnd"),
        ("|", "BitOr"),
        ("^", "BitXor"),
        ("<<", "Shl"),
        (">>", "Shr"),
    ];
    let name = path
        .rsplit("::")
        .next()
        .unwrap_or(path)
        .split('<')
        .next()
        .unwrap_or_default();
    let (base, rule) = name
        .strip_suffix("Assign")
        .map_or((name, "clippy::suspicious_arithmetic_impl"), |b| {
            (b, "clippy::suspicious_op_assign_impl")
        });
    let Some(body) = child(m, N::Block).filter(|_| TRAITS.iter().any(|(_, t)| *t == base)) else {
        return;
    };
    let closures: Vec<Span> = body.descendants().filter(|n| closure(*n)).map(|n| n.range()).collect();
    // The flag tells a binary operator. Clippy reports no `-` or `!` before a value.
    let operators: Vec<(Node<'_>, bool)> = body
        .descendants()
        .filter(|n| {
            !closures
                .iter()
                .any(|r| r.start < n.range().start && n.range().end <= r.end)
        })
        .filter_map(|n| match n.kind() {
            N::Binary => binary(n)
                .map(|[_, o, _]| (o, true))
                .filter(|(o, _)| !matches!(src(*o), "=" | "as")),
            N::Prefix => first(n).filter(|o| matches!(src(*o), "-" | "!")).map(|o| (o, false)),
            _ => None,
        })
        .collect();
    if let [(o, true)] = operators[..]
        && let Some((symbol, owner)) = TRAITS.iter().find(|(s, _)| *s == src(o).trim_end_matches('='))
        && *owner != base
    {
        out.add(
            rule,
            format!("suspicious use of `{symbol}` in `{name}` impl"),
            o.range(),
        );
    }
}
