use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for f in functions(root) {
        let Some(block) = child(f, N::Block) else { continue };
        let statements: Vec<_> = block.child_nodes().collect();
        let assign = |s| one(s).and_then(|n| op(n, "="));
        for p in statements.windows(3) {
            if let (Some((tmp, v)), Some((a, b)), Some((x, y))) = (binding(p[0]), assign(p[1]), assign(p[2]))
                && src(v) == src(a)
                && src(b) == src(x)
                && src(tmp) == src(y)
                && a.kind() == N::Path
                && b.kind() == N::Path
            {
                let (a, b) = (src(a), src(b));
                out.add(
                    "clippy::manual_swap",
                    format!("this looks like you are swapping `{a}` and `{b}` manually"),
                    p[0].range().start..p[2].range().end,
                )
                .replace(MACHINE, format!("std::mem::swap(&mut {a}, &mut {b});"));
            }
        }
        for p in statements.windows(2) {
            if let (Some((a, b)), Some((x, y))) = (assign(p[0]), assign(p[1]))
                && src(a) == src(y)
                && src(b) == src(x)
                && src(a) != src(b)
            {
                out.add(
                    "clippy::almost_swapped",
                    format!("this looks like you are trying to swap `{}` and `{}`", src(a), src(b)),
                    p[0].range().start..y.range().end,
                );
            }
        }
        for (i, s) in statements.iter().copied().enumerate() {
            if let Some((l, r)) = assign(s)
                && first(l).is_some_and(|n| n.kind() == N::Aggregate)
            {
                out.add(
                    "clippy::temporary_assignment",
                    "assignment to temporary",
                    l.range().start..r.range().end,
                );
            }
            if let Some((_, v)) = binding(s)
                && let Some(t) = child(s, N::Type)
                && v.kind() == N::Literal
                && src(v).ends_with(src(t))
            {
                out.add(
                    "clippy::redundant_type_annotations",
                    "redundant type annotation",
                    s.range(),
                );
            }
            if let Some(v) = one(s) {
                if v.kind() == N::Block
                    && let Some(inner) = one(v)
                {
                    if src(s).ends_with(';') && !src(inner).ends_with(';') {
                        out.add(
                            "clippy::semicolon_inside_block",
                            "consider moving the `;` inside the block for consistent formatting",
                            s.range(),
                        )
                        .parts(
                            MACHINE,
                            vec![
                                (v.range().end..s.range().end, String::new()),
                                (end_of(inner), ";".into()),
                            ],
                        );
                    } else if i + 1 < statements.len() && src(inner).ends_with(';') && !src(s).ends_with(';') {
                        out.add(
                            "clippy::semicolon_outside_block",
                            "consider moving the `;` outside the block for consistent formatting",
                            v.range(),
                        )
                        .parts(
                            MACHINE,
                            vec![
                                (inner.range().end - 1..inner.range().end, String::new()),
                                (end_of(v), ";".into()),
                            ],
                        );
                    }
                } else if v.kind() == N::Postfix
                    && !src(s).ends_with(';')
                    && src(block).contains('\n')
                    && child(f, N::Type).is_none()
                {
                    out.add(
                        "clippy::semicolon_if_nothing_returned",
                        "consider adding a `;` to the last statement for consistent formatting",
                        v.range(),
                    )
                    .replace(MACHINE, format!("{};", src(v)));
                } else if branches(v).is_some() && src(s).ends_with(';') {
                    out.add(
                        "clippy::unnecessary_semicolon",
                        "unnecessary semicolon",
                        v.range().end..s.range().end,
                    )
                    .replace(MACHINE, "");
                }
            }
            for n in s.descendants() {
                if n.kind() == N::Postfix {
                    if let Some(fun) = arg(n)
                        && let Some(r) = method(n, "map")
                        && let Some((x, body)) = src(fun).strip_prefix('|').and_then(|v| v.split_once('|'))
                    {
                        if let Some(path) = body.strip_suffix(&format!("({x})"))
                            && body.starts_with("u64::")
                        {
                            out.add("clippy::redundant_closure", "redundant closure", fun.range())
                                .replace(MACHINE, path.to_owned());
                        } else if body == format!("{x}.count_ones()") && ty(f, src(r)) == Some("Option<u32>") {
                            out.add(
                                "clippy::redundant_closure_for_method_calls",
                                "redundant closure",
                                fun.range(),
                            )
                            .replace(MACHINE, "u32::count_ones");
                        }
                    }
                    if src(n).starts_with("(|")
                        && arg(n).is_some()
                        && token(n, "?").is_none()
                        && token(n, "return").is_none()
                    {
                        out.add(
                            "clippy::redundant_closure_call",
                            "try not to call a closure in the expression where it is declared",
                            n.range(),
                        );
                    }
                    if let Some(x) = arg(n)
                        && let Some(key) = src(x).strip_prefix('*')
                        && ty(f, key) == Some("&&str")
                    {
                        out.add(
                            "clippy::explicit_auto_deref",
                            "deref which would be done by auto-deref",
                            x.range(),
                        )
                        .replace(MACHINE, key.to_owned());
                    }
                }
                if n.kind() == N::Expression
                    && src(n) == "continue"
                    && src(s).starts_with("for ")
                    && src(s).ends_with("{continue;} }")
                {
                    out.add(
                        "clippy::needless_continue",
                        "this `continue` expression is redundant",
                        n.range(),
                    );
                }
                if n.kind() == N::Range {
                    for a in n.child_nodes().filter(|a| a.kind() == N::Aggregate) {
                        if let Some(x) = one(a)
                            && integer(x).is_some()
                        {
                            out.add(
                                "clippy::needless_parens_on_range_literals",
                                "needless parenthesis on range literals can be removed",
                                a.range(),
                            )
                            .replace(MACHINE, src(x).to_owned());
                        }
                    }
                }
            }
        }
    }
}
