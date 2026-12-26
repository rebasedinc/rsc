use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        &[
            "clippy::manual_ignore_case_cmp",
            "clippy::string_add",
            "clippy::string_add_assign",
        ],
        Check::Node(&[Form::Binary], joined),
    ),
    Row(
        &["clippy::manual_string_new"],
        Check::Node(&[Form::Call, Form::Method], |_, n, out| {
            if method(n, "to_string").is_some_and(|v| src(v) == "\"\"")
                || direct_call(n, "String::from").is_some_and(|v| src(v) == "\"\"")
            {
                out.add(
                    "clippy::manual_string_new",
                    "empty String is being created manually",
                    n.range(),
                )
                .replace(MACHINE, "String::new()");
            }
        }),
    ),
    Row(&["clippy::format_push_string"], Check::Node(&[Form::Method], pushed)),
    Row(
        &["clippy::unnecessary_owned_empty_strings"],
        Check::Node(&[Form::Call], |cx, n, out| {
            if let Some(a) = arg(n).filter(|a| src(*a) == "&String::new()")
                && let Some(callee) = first(n)
                && items(cx.root).any(|i| {
                    name(i) == Some(src(callee))
                        && params(i).next().and_then(|p| child(p, N::Type)).map(src) == Some("&str")
                })
            {
                out.add(
                    "clippy::unnecessary_owned_empty_strings",
                    "usage of `&String::new()` for a function expecting a `&str` argument",
                    a.range(),
                )
                .replace(MACHINE, "\"\"");
            }
        }),
    ),
    Row(
        &["clippy::literal_string_with_formatting_args"],
        Check::Node(&[Form::Literal], |cx, n, out| {
            for (i, _) in src(n).match_indices('{').filter(|_| src(n).starts_with('"')) {
                if let Some((v, _)) = src(n).get(i + 1..).and_then(|s| s.split_once('}'))
                    && !src(n).get(..i).is_some_and(|s| s.ends_with('{'))
                    && cx.inner.and_then(|f| ty(f, v)).is_some()
                {
                    let start = n.range().start + i;
                    out.add(
                        "clippy::literal_string_with_formatting_args",
                        "this looks like a formatting argument but it is not part of a formatting macro",
                        start..start + v.len() + 2,
                    );
                }
            }
        }),
    ),
    Row(
        &["clippy::useless_concat"],
        Check::Node(&[Form::Macro], |_, n, out| {
            if called(n) == Some("concat")
                && let Some(group) = child(n, N::TokenTree)
                && let Some(content) = group.parse_expression()
                && let Some(lit) = content.root().descendants().find(|c| c.kind() == N::Literal)
                && group.text().len() == lit.text().len() + 2
            {
                out.add("clippy::useless_concat", "unneeded use of `concat!` macro", n.range())
                    .replace(MACHINE, src(lit).to_owned());
            }
        }),
    ),
];

fn joined<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    const ASSIGN: &str = "clippy::string_add_assign";
    let string = |v: Node<'_>| cx.inner.and_then(|f| ty(f, src(v))) == Some("String");
    // `s = s + x` for a parameter with the type `String`.
    let assigns = |n: Node<'_>| {
        op(n, "=").is_some_and(|(a, b)| op(b, "+").is_some_and(|(v, _)| v.text() == a.text()) && string(a))
    };
    if assigns(n) {
        out.add(
            ASSIGN,
            "you assigned the result of adding something to this string. Consider using `String::push_str()` instead",
            n.range(),
        );
    } else if let Some((v, _)) = op(n, "+") {
        // The other rule reports the whole assignment when it is on.
        if string(method(v, "clone").unwrap_or(v))
            && !(cx.parents(n).next().is_some_and(assigns) && cx.on(ASSIGN, n.range().start))
        {
            out.add(
                "clippy::string_add",
                "you added something to a string. Consider using `String::push_str()` instead",
                n.range(),
            );
        }
    } else if let Some((a, b)) = op(n, "==")
        && let (Some(v), Some(w)) = (method(a, "to_ascii_lowercase"), method(b, "to_ascii_lowercase"))
    {
        out.add(
            "clippy::manual_ignore_case_cmp",
            "manual case-insensitive ASCII comparison",
            n.range(),
        )
        .replace(MACHINE, format!("{}.eq_ignore_ascii_case({})", src(v), src(w)));
    }
}

fn pushed<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(dest) = method(n, "push_str") else { return };
    let Some(args) = arg(n).and_then(|a| src(a).strip_prefix("&format!(")) else {
        return;
    };
    let hit = out.add(
        "clippy::format_push_string",
        "`format!(..)` appended to existing `String`",
        n.range(),
    );
    // A separate primitive argument cannot read the destination while we write to it.
    let ty = |key| cx.inner.and_then(|f| ty(f, key));
    if ty(src(dest)) == Some("String")
        && let Some(value) = args
            .strip_prefix(r#""{}","#)
            .and_then(|s| s.strip_suffix(')'))
            .map(str::trim)
        && ty(value).is_some_and(integer_type)
    {
        let name = src(dest);
        hit.replace(REVIEW, format!(
            r#"std::fmt::Write::write_fmt(&mut {name}, format_args!("{{}}", {value})).expect("writing an integer to a String cannot fail")"#
        ));
    }
}
