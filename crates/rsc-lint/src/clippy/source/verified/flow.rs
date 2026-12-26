use super::*;
use std::collections::{BTreeMap, btree_map::Entry};

pub(super) const ROWS: &[Row] = &[
    Row(&["clippy::missing_const_for_fn"], Check::Node(&[Form::Fn], constant)),
    Row(
        &["clippy::debug_assert_with_mut_call"],
        Check::Node(&[Form::Macro], asserted),
    ),
    Row(
        &["clippy::undocumented_may_panic_call"],
        Check::Node(&[Form::Method], panics),
    ),
    Row(
        &["clippy::mixed_read_write_in_expression"],
        Check::Node(&[Form::Aggregate], unsequenced),
    ),
    Row(
        &["clippy::missing_const_for_thread_local"],
        Check::Node(&[Form::Item], thread),
    ),
    Row(
        &[
            "clippy::print_in_format_impl",
            "clippy::suspicious_arithmetic_impl",
            "clippy::suspicious_op_assign_impl",
            "clippy::unconditional_recursion",
        ],
        Check::Node(&[Form::Impl], methods),
    ),
    Row(&["clippy::single_call_fn"], Check::File(single_calls)),
];

fn constant<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_none()
        && let Some(b) = child(i, N::Block)
        && !word(i, "const")
        && nodes(b, N::Postfix).next().is_none()
        && nodes(b, N::Expression).next().is_none()
        && params(i).all(|p| child(p, N::Type).is_some_and(|t| matches!(src(t), "i32" | "u32" | "u8")))
    {
        out.add("clippy::missing_const_for_fn", "this could be a `const fn`", i.range())
            .edit(start_of(i), MACHINE, "const ");
    }
}

fn asserted<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if cx.top.is_some_and(function)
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
}

// The pinned rule reads no other source than `may-panic-functions` of `clippy.toml`.
fn panics<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(v) = method(n, "unwrap")
        && let Some(i) = cx.top.filter(|i| function(*i))
        && ty(i, src(v)).is_some_and(|s| s.starts_with("Option<"))
        && !src(i).contains("// Panic:")
        && cx
            .config
            .strings("may-panic-functions")
            .iter()
            .any(|p| matches!(*p, "std::option::Option::unwrap" | "core::option::Option::unwrap"))
    {
        out.add(
            "clippy::undocumented_may_panic_call",
            "call to a function that may panic is not documented with a `// Panic:` comment",
            n.range(),
        );
    }
}

fn unsequenced<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if cx.top.is_some_and(function)
        && let (Some(x), Some(body)) = (first(n), child(n, N::Block))
        && nodes(body, N::Binary).any(|w| op(w, "+=").is_some_and(|(p, _)| src(p) == src(x)))
    {
        out.add(
            "clippy::mixed_read_write_in_expression",
            format!("unsequenced read of `{}`", src(x)),
            x.range(),
        );
    }
}

fn thread<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_none()
        && src(i).starts_with("thread_local!")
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
}

fn methods<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(t) = child(i, N::Type).filter(|_| cx.item.is_none()) else {
        return;
    };
    for m in items(i).filter(|n| function(*n)) {
        if word(i, "for") {
            suspicious(src(t), m, out);
        }
        match src(t) {
            "std::fmt::Display" => {
                for x in nodes(m, N::Expression).filter(|x| src(*x).starts_with("println!(")) {
                    out.add(
                        "clippy::print_in_format_impl",
                        "use of `println!` in `Display` impl",
                        x.range(),
                    );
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
                    );
                }
            }
            _ => {}
        }
    }
}

// Index local definitions. Drop a function on its second use, including uses as a function value.
fn single_calls<'a>(cx: &Cx<'a>, out: &mut Output) {
    let root = cx.root;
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
            functions.insert(key, (declared(item), false));
        }
    }
    if functions.is_empty() {
        return;
    }
    let skip = |kind| matches!(kind, N::Type | N::Pattern | N::Attribute | N::Generics);
    let paths = root
        .descendants_pruned(skip)
        .filter(|n| !matches!(n.kind(), N::Expression | N::Item) || child(*n, N::TokenTree).is_none())
        .flat_map(Node::child_nodes)
        .filter(|n| n.kind() == N::Path && identifier(*n));
    for path in paths {
        if let Entry::Occupied(mut entry) = functions.entry(symbol(src(path)))
            && std::mem::replace(&mut entry.get_mut().1, true)
        {
            entry.remove();
        }
    }
    for (def, _) in functions.into_values().filter(|(_, used)| *used) {
        out.add("clippy::single_call_fn", "this function is only used once", def);
    }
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
