use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for item in items(root) {
        let Some(block) = child(item, N::Block) else { continue };
        let body: Vec<_> = block.child_nodes().collect();
        let mut reserve = None;
        for (i, &s) in body.iter().enumerate() {
            // A reserve sequence finishes at the next unrelated statement, after its local checks.
            let pending = reserve.take_if(|r: &mut Span| r.end <= s.range().start);
            if let Some(init) = s.child_nodes().last()
                && let Some(p) = child(s, N::Pattern)
            {
                if let Some(key) = src(p).strip_prefix("mut ")
                    && let Some(rest) = body.get(i + 1..)
                {
                    sequence(s, key, init, rest, &mut reserve, out);
                }
                if child(s, N::Type).is_some_and(|t| src(t).starts_with("Box<"))
                    && src(init) == "Box::new(String::new())"
                {
                    out.add("clippy::box_default", "`Box::new(_)` of default value", init.range())
                        .replace(MACHINE, "Box::default()");
                }
            }
            if let Some(r) = pending {
                report_reserve(r, out);
            }
            for n in s.descendants() {
                match n.kind() {
                    N::Postfix => call(root, item, n, out),
                    N::Binary => {
                        if let Some((a, b)) = op(n, "=")
                            && ty(item, src(a)).is_some_and(|t| t.starts_with("Box<"))
                            && first(b).is_some_and(|v| src(v) == "Box::new")
                            && let Some(v) = arg(b)
                        {
                            out.add("clippy::replace_box", "creating a new box", n.range())
                                .replace(MACHINE, format!("*{} = {}", src(a), src(v)));
                        }
                    }
                    N::Expression if src(n).starts_with("vec![") => vector(root, item, n, s, out),
                    _ => {}
                }
            }
        }
        if let Some(r) = reserve {
            report_reserve(r, out);
        }
    }
}

fn report_reserve(r: Span, out: &mut Output) {
    out.add(
        "clippy::reserve_after_initialization",
        "call to `reserve` immediately after creation",
        r,
    );
}

fn sequence(s: Node<'_>, key: &str, init: Node<'_>, rest: &[Node<'_>], reserve: &mut Option<Span>, out: &mut Output) {
    let Some(next) = rest.first().copied() else { return };
    let Some(call) = one(next) else { return };
    if !call.method_receiver().is_some_and(|v| src(v) == key) || !src(init).starts_with("Vec::") {
        return;
    }
    match method_name(call) {
        Some("push") if src(init).ends_with("::new()") => {
            let last = rest
                .iter()
                .take_while(|n| one(**n).and_then(|v| method(v, "push")).is_some_and(|v| src(v) == key))
                .last();
            if let Some(last) = last {
                out.add(
                    "clippy::vec_init_then_push",
                    "calls to `push` immediately after creation",
                    s.range().start..last.range().end,
                );
            }
        }
        Some("reserve") if src(init).ends_with("::new()") => {
            let end = rest
                .iter()
                .take_while(|n| {
                    one(**n)
                        .and_then(|v| method(v, "reserve"))
                        .is_some_and(|v| src(v) == key)
                })
                .last()
                .unwrap_or(&next)
                .range()
                .end;
            *reserve = Some(s.range().start..end);
        }
        Some("resize") if src(init).contains("::with_capacity(") => {
            if let (Some(x), Some(y)) = (arg(init), arg(call))
                && x.text() == y.text()
                && call.child_nodes().nth(2).is_some_and(|z| src(z) == "0")
            {
                out.add(
                    "clippy::slow_vector_initialization",
                    "slow zero-filling initialization",
                    init.range().start..call.range().end,
                )
                .replace(MACHINE, format!("vec![0; {}]", src(x)));
            }
        }
        _ => {}
    }
}

fn call(root: Node<'_>, item: Node<'_>, n: Node<'_>, out: &mut Output) {
    let (Some(callee), Some(v)) = (first(n), arg(n)) else {
        return;
    };
    let path = src(callee);
    match path {
        "mem::replace" => {
            if let Some(dest) = src(v).strip_prefix("&mut ")
                && let Some(value) = n.child_nodes().nth(2)
            {
                match src(value) {
                    "None" => out
                        .add(
                            "clippy::mem_replace_option_with_none",
                            "replacing an `Option` with `None`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{dest}.take()")),
                    "String::new()" => out
                        .add(
                            "clippy::mem_replace_with_default",
                            "replacing a value of type `T` with `T::default()`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("std::mem::take({})", src(v))),
                    "mem::uninitialized()" => {
                        out.add(
                            "clippy::mem_replace_with_uninit",
                            "replacing with `mem::uninitialized()`",
                            n.range(),
                        );
                    }
                    _ => {
                        if first(value).is_some_and(|f| src(f) == "Some")
                            && let Some(x) = arg(value)
                        {
                            out.add(
                                "clippy::mem_replace_option_with_some",
                                "replacing an `Option` with `Some(..)`",
                                n.range(),
                            )
                            .replace(MACHINE, format!("{dest}.replace({})", src(x)));
                        }
                    }
                }
            }
        }
        "drop" | "mem::forget" => {
            if let Some(ctor) = first(v)
                && items(root).any(|i| word(i, "struct") && name(i) == Some(src(ctor)))
            {
                let report = if path == "drop" {
                    out.add("clippy::drop_non_drop", "call to `std::mem::drop` with a value that does not implement `Drop`. Dropping such a type only extends its contained lifetimes",n.range())
                } else {
                    out.add("clippy::forget_non_drop", "call to `std::mem::forget` with a value that does not implement `Drop`. Forgetting such a type is the same as dropping it",n.range())
                };
                report.also(v.range());
            }
        }
        _ if path.starts_with("Vec::") && path.ends_with("::with_capacity") && src(v) == "0" => {
            out.add(
                "clippy::with_capacity_zero",
                "calling `with_capacity(0)` is equivalent to `new()`",
                n.range(),
            )
            .edit(
                callee.range().end - "with_capacity".len()..n.range().end,
                MACHINE,
                "new()",
            );
        }
        _ if path.ends_with("::from") => {
            if let Some(t) = ty(item, src(v))
                && path.strip_suffix("::from") == Some(t)
            {
                out.add(
                    "clippy::useless_conversion",
                    format!("useless conversion to the same type: `{t}`"),
                    n.range(),
                )
                .replace(MACHINE, src(v).to_owned());
            }
        }
        _ if src(v).starts_with("&vec![") => {
            if items(root).any(|f| {
                name(f) == Some(path)
                    && params(f)
                        .next()
                        .and_then(|p| child(p, N::Type))
                        .is_some_and(|t| src(t).starts_with("&["))
            }) && let Some(array) = src(v).strip_prefix("&vec!")
                && !array.contains(';')
            {
                out.add("clippy::useless_vec", "useless use of `vec!`", v.range())
                    .replace(MACHINE, format!("&{array}"));
            }
        }
        _ => {}
    }
}

fn vector(root: Node<'_>, item: Node<'_>, n: Node<'_>, s: Node<'_>, out: &mut Output) {
    let Some(tree) = child(n, N::TokenTree).and_then(Node::parse_expression) else {
        return;
    };
    let group = tree.root();
    if word(group, ";")
        && let (Some(v), Some(count)) = (first(group), arg(group))
    {
        if src(v).starts_with("Vec::") && src(v).contains("::with_capacity(") && integer(count).is_some_and(|x| x > 1) {
            out.add(
                "clippy::repeat_vec_with_capacity",
                "repeating `Vec::with_capacity` using `vec![x; n]`, which does not retain capacity",
                n.range(),
            )
            .replace(
                REVIEW,
                format!("(0..{}).map(|_| {}).collect::<Vec<_>>()", src(count), src(v)),
            );
        } else if src(count) == "0"
            && v.kind() == N::Postfix
            && let Some(callee) = first(v)
            && let Some(t) = items(root)
                .find(|f| name(*f) == Some(src(callee)))
                .and_then(|f| child(f, N::Type))
            && first(s).is_some_and(|p| src(p) == "_")
        {
            out.add(
                "clippy::zero_repeat_side_effects",
                "expression with side effects as the initial value in a zero-sized array initializer",
                s.range(),
            )
            .replace(
                UNSPECIFIED,
                format!("{};\n{}let _: std::vec::Vec<{}> = vec![];", src(v), indent(s), src(t)),
            );
        }
    } else if let Some(range) = one(group)
        && range.kind() == N::Range
        && let Some((_, end)) = op(range, "..")
        && let Some(t) = ty(item, src(end))
    {
        out.add(
            "clippy::single_range_in_vec_init",
            "a `Vec` of `Range` that is only one element",
            n.range(),
        )
        .replace(REVIEW, format!("({}).collect::<std::vec::Vec<{t}>>()", src(range)));
    }
}
