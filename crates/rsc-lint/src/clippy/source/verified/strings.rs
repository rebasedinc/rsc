use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, assign: bool) {
    for item in items(root) {
        let mut assigned = None;
        for n in item.descendants() {
            match n.kind() {
                N::Binary => {
                    if assign
                        && let Some((a, b)) = op(n, "=")
                        && let Some((v, _)) = op(b, "+")
                        && v.text() == a.text()
                        && ty(item, src(a)) == Some("String")
                    {
                        assigned = Some(b.range());
                        out.add(
                            "clippy::string_add_assign",
                            "you assigned the result of adding something to this string. Consider using `String::push_str()` instead",
                            n.range(),
                        );
                    } else if let Some((v, _)) = op(n, "+")
                        && assigned != Some(n.range())
                        && ty(item, src(method(v, "clone").unwrap_or(v))) == Some("String")
                    {
                        out.add(
                            "clippy::string_add",
                            "you added something to a string. Consider using `String::push_str()` instead",
                            n.range(),
                        );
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
                N::Postfix => {
                    if method(n, "to_string").is_some_and(|v| src(v) == "\"\"")
                        || first(n).is_some_and(|v| src(v) == "String::from")
                            && arg(n).is_some_and(|v| src(v) == "\"\"")
                    {
                        out.add(
                            "clippy::manual_string_new",
                            "empty String is being created manually",
                            n.range(),
                        )
                        .replace(MACHINE, "String::new()");
                    } else if let Some(dest) = method(n, "push_str")
                        && let Some(args) = arg(n).and_then(|a| src(a).strip_prefix("&format!("))
                    {
                        let hit = out.add(
                            "clippy::format_push_string",
                            "`format!(..)` appended to existing `String`",
                            n.range(),
                        );
                        // A separate primitive argument cannot read the destination while we write to it.
                        if ty(item, src(dest)) == Some("String")
                            && let Some(value) = args
                                .strip_prefix(r#""{}","#)
                                .and_then(|s| s.strip_suffix(')'))
                                .map(str::trim)
                            && ty(item, value).is_some_and(integer_type)
                        {
                            let name = src(dest);
                            hit.replace(REVIEW, format!(
                                r#"std::fmt::Write::write_fmt(&mut {name}, format_args!("{{}}", {value})).expect("writing an integer to a String cannot fail")"#
                            ));
                        }
                    } else if let Some(a) = arg(n)
                        && src(a) == "&String::new()"
                        && let Some(callee) = first(n)
                        && items(root).any(|i| {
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
                }
                N::Literal if src(n).starts_with('"') => {
                    for (i, _) in src(n).match_indices('{') {
                        if let Some((v, _)) = src(n).get(i + 1..).and_then(|s| s.split_once('}'))
                            && ty(item, v).is_some()
                            && !src(n).get(..i).is_some_and(|s| s.ends_with('{'))
                        {
                            let start = n.range().start + i;
                            out.add(
                                "clippy::literal_string_with_formatting_args",
                                "this looks like a formatting argument but it is not part of a formatting macro",
                                start..start + v.len() + 2,
                            );
                        }
                    }
                }
                N::Expression if src(n).starts_with("concat!") => {
                    if let Some(group) = child(n, N::TokenTree).and_then(Node::parse_expression)
                        && let Some(lit) = group.root().descendants().find(|c| c.kind() == N::Literal)
                        && child(n, N::TokenTree).is_some_and(|g| g.text().len() == lit.text().len() + 2)
                    {
                        out.add("clippy::useless_concat", "unneeded use of `concat!` macro", n.range())
                            .replace(MACHINE, src(lit).to_owned());
                    }
                }
                _ => {}
            }
        }
    }
}
