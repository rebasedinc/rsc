use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for item in items(root) {
        for n in item.descendants().filter(|n| n.kind() == N::Binary) {
            if let Some((a, b)) = op(n, "||")
                && let Some((v, w)) = op(b, "&&")
                && a.text() == v.text()
            {
                out.add(
                    "clippy::overly_complex_bool_expr",
                    "this boolean expression contains a logic bug",
                    n.range(),
                )
                .also(w.range())
                .replace(UNSPECIFIED, src(a).to_owned());
            }
        }
        for n in item.descendants() {
            if let Some((test, yes, no)) = branches(n) {
                conditional(item, n, test, yes, no, out);
            } else if let Some((a, b)) = op(n, "==")
                && n.kind() == N::Binary
            {
                let v = src(a);
                match src(b) {
                    "true" => out
                        .add(
                            "clippy::bool_comparison",
                            "equality checks against true are unnecessary",
                            n.range(),
                        )
                        .replace(MACHINE, v.to_owned()),
                    "\"\"" => out
                        .add("clippy::comparison_to_empty", "comparison to empty slice", n.range())
                        .replace(MACHINE, format!("{v}.is_empty()")),
                    "None" => out
                        .add(
                            "clippy::partialeq_to_none",
                            "binary comparison to literal `Option::None`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{v}.is_none()")),
                    "0" => {
                        if let Some(s) = method(a, "len") {
                            out.add("clippy::len_zero", "length comparison to zero", n.range())
                                .replace(MACHINE, format!("{}.is_empty()", src(s)));
                        }
                    }
                    _ => {}
                }
            } else if n.kind() == N::Prefix
                && src(n).starts_with('!')
                && let Some(v) = arg(n)
            {
                if let Some(x) = src(v).strip_prefix('!') {
                    out.add(
                        "clippy::nonminimal_bool",
                        "this boolean expression can be simplified",
                        n.range(),
                    )
                    .replace(UNSPECIFIED, x.to_owned());
                } else if let Some(x) = method(v, "is_some") {
                    out.add(
                        "clippy::nonminimal_bool",
                        "this boolean expression can be simplified",
                        n.range(),
                    )
                    .replace(MACHINE, format!("{}.is_none()", src(x)));
                }
            }
        }
    }
}

fn conditional(item: Node<'_>, n: Node<'_>, test: Node<'_>, yes: Node<'_>, no: Option<Node<'_>>, out: &mut Output) {
    let c = src(test);
    let Some(other) = no else {
        if first(yes).is_none() {
            out.add("clippy::needless_ifs", "this `if` branch is empty", n.range())
                .replace(MACHINE, "");
        }
        if let Some(nested) = inner(yes) {
            if let Some((_, _, None)) = branches(nested) {
                out.add(
                    "clippy::collapsible_if",
                    "this `if` statement can be collapsed",
                    n.range(),
                )
                .parts(
                    MACHINE,
                    vec![
                        (test.range().end..yes.range().start + 1, String::new()),
                        (nested.range().end..yes.range().end, String::new()),
                        (nested.range().start..nested.range().start + 2, "&&".into()),
                    ],
                );
            } else if let Some(msg) = src(nested).strip_prefix("panic!(").and_then(|v| v.strip_suffix(')')) {
                out.add(
                    "clippy::manual_assert",
                    "only a `panic!` in `if`-then statement",
                    n.range(),
                )
                .replace(MACHINE, format!("assert!(!{c}, {msg});"));
            }
        }
        return;
    };
    if let Some((next, greater, equal)) = branches(other) {
        if test.text() == next.text() {
            out.add(
                "clippy::ifs_same_cond",
                "these `if` branches have the same condition",
                test.range(),
            )
            .also(next.range());
        }
        if let (Some((a, b)), Some((v, w))) = (op(test, "<"), op(next, ">"))
            && a.text() == v.text()
            && b.text() == w.text()
        {
            let hit = out.add(
                "clippy::comparison_chain",
                "`if` chain can be rewritten with `match`",
                n.range(),
            );
            if let Some(equal) = equal
                && equal.kind() == N::Block
                && b.kind() == N::Literal
                && ty(item, src(a)).is_some_and(integer_type)
                && standalone(item, n)
            {
                hit.replace(
                    REVIEW,
                    format!(
                        "match {}.cmp(&{}) {{ std::cmp::Ordering::Less => {}, \
                     std::cmp::Ordering::Greater => {}, std::cmp::Ordering::Equal => {} }}",
                        src(a),
                        src(b),
                        src(yes),
                        src(greater),
                        src(equal)
                    ),
                );
            }
        }
        return;
    }
    if yes.text() == other.text() {
        out.add(
            "clippy::if_same_then_else",
            "this `if` has identical blocks",
            yes.range(),
        )
        .also(other.range());
        return;
    }
    if let Some(positive) = c.strip_prefix('!') {
        out.add("clippy::if_not_else", "unnecessary boolean `not` operation", n.range())
            .replace(MACHINE, format!("if {positive} {} else {}", src(other), src(yes)));
    }
    let (Some(a), Some(b)) = (inner(yes), inner(other)) else {
        return;
    };
    if branches(b).is_some() {
        out.add(
            "clippy::collapsible_else_if",
            "this `else { if .. }` block can be collapsed",
            other.range(),
        )
        .replace(MACHINE, src(b).to_owned());
    }
    match (src(a), src(b)) {
        ("1", "0") => out
            .add(
                "clippy::bool_to_int_with_if",
                "boolean to int conversion using if",
                n.range(),
            )
            .replace(MACHINE, format!("i32::from({c})")),
        ("true", "false") => out
            .add(
                "clippy::needless_bool",
                "this if-then-else expression returns a bool literal",
                n.range(),
            )
            .replace(MACHINE, c.to_owned()),
        (x, "false") if a.kind() == N::Path => out
            .add(
                "clippy::ifs_as_logical_ops",
                "`if` expression that could be written as a logical && expression",
                n.range(),
            )
            .replace(MACHINE, format!("{c} && {x}")),
        (_, "None") if first(a).is_some_and(|v| src(v) == "Some") => {
            if let Some(v) = arg(a) {
                out.add(
                    "clippy::if_then_some_else_none",
                    "this could be simplified with `bool::then_some`",
                    n.range(),
                )
                .replace(MACHINE, format!("{c}.then_some({})", src(v)));
            }
        }
        _ => {
            if let (Some((x, v)), Some((y, w))) = (op(a, "="), op(b, "="))
                && x.text() == y.text()
                && src(v) == "true"
                && src(w) == "false"
            {
                out.add(
                    "clippy::needless_bool_assign",
                    "this if-then-else expression assigns a bool literal",
                    n.range(),
                )
                .replace(MACHINE, format!("{} = {c};", src(x)));
            }
        }
    }
}
