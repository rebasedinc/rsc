use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, origins: &[(&str, Span)]) {
    let mut late = Output::default();
    let origin = |key: &str| origins.iter().find(|(s, _)| *s == key).map(|(_, r)| r.clone());
    for i in items(root) {
        if function(i)
            && let (Some(k), Some(b)) = (name(i), child(i, N::Block))
        {
            let calls = nodes(root, N::Postfix)
                .filter_map(first)
                .filter(|c| src(*c) == k)
                .collect::<Vec<_>>();
            if let [call] = calls.as_slice() {
                late.add("clippy::single_call_fn", "this function is only used once", i.range())
                    .also(call.range());
            }
            if let Some(call) = nodes(b, N::Postfix).find(|x| first(*x).is_some_and(|p| src(p) == k)) {
                if k == "main"
                    && let Some(p) = first(call)
                {
                    out.add("clippy::main_recursion", "recursing into entrypoint `main`", p.range());
                }
                for p in params(i).filter_map(first) {
                    if let [r] = occurrences(b, src(p)).as_slice()
                        && call.range().contains(&r.start)
                    {
                        out.add(
                            "clippy::only_used_in_recursion",
                            "parameter is only used in recursion",
                            p.range(),
                        )
                        .also(r.clone());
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
                if let Some(v) = method(n, "unwrap")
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
            if let Some(key) = name(m)
                && let [a, b] = occurrences(m, "self").as_slice()
                && src(m).contains(&format!("self.{key}("))
            {
                out.add(
                    "clippy::self_only_used_in_recursion",
                    "`self` is only used in recursion",
                    a.clone(),
                )
                .also(b.clone());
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
                "std::ops::Add" => {
                    if let Some(r) = nodes(m, N::Operator).find(|o| src(*o) == "-") {
                        out.add(
                            "clippy::suspicious_arithmetic_impl",
                            "suspicious use of `-` in `Add` impl",
                            r.range(),
                        );
                    }
                }
                "std::ops::AddAssign" => {
                    if let Some(r) = nodes(m, N::Operator).find(|o| src(*o) == "-=") {
                        out.add(
                            "clippy::suspicious_op_assign_impl",
                            "suspicious use of `-` in `AddAssign` impl",
                            r.range(),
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
                        )
                        .also(v.range());
                    }
                }
                _ => {}
            }
        }
    }
    out.0.extend(late.0);
}
