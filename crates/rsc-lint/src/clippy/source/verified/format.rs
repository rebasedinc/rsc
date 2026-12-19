use super::*;

/// The formatting trait of one placeholder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trait {
    Display,
    Debug,
    Other,
}

// The placeholders of a format string literal: the argument index and the trait. `named[k]` is the name of argument
// `k`, or empty. An inline name such as `{x}` that no argument gives has no index. A width or a precision from an
// argument (`$`, `*`) and a `\u{..}` escape give no result.
fn placeholders(literal: &str, named: &[&str]) -> Option<Vec<(Option<usize>, Trait)>> {
    let raw = literal.starts_with('r');
    let body = literal
        .trim_start_matches('r')
        .trim_matches('#')
        .strip_prefix('"')?
        .strip_suffix('"')?;
    if !raw && body.contains("\\u{") {
        return None;
    }
    let mut out = Vec::new();
    let (mut next, mut rest) = (0, body);
    while let Some(i) = rest.find(['{', '}']) {
        let tail = rest.get(i..)?;
        if tail.starts_with("{{") || tail.starts_with("}}") {
            rest = tail.get(2..)?;
            continue;
        }
        let end = tail.find('}').filter(|_| tail.starts_with('{'))?;
        let inner = tail.get(1..end)?;
        rest = tail.get(end + 1..)?;
        let (argument, spec) = inner.split_once(':').unwrap_or((inner, ""));
        if spec.contains(['$', '*']) {
            return None;
        }
        let argument = argument.trim();
        let index = if argument.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            argument
                .parse::<usize>()
                .ok()
                .or_else(|| named.iter().position(|n| *n == argument))
        };
        let format = match spec.chars().last() {
            Some('?') => Trait::Debug,
            Some('x' | 'X' | 'o' | 'b' | 'e' | 'E' | 'p') => Trait::Other,
            _ => Trait::Display,
        };
        out.push((index, format));
    }
    Some(out)
}

// The pinned `useless_borrows_in_formatting`: a `&` before an argument of a `Display` or `Debug` placeholder of a
// standard formatting macro. A borrow of a dereference or of a range index stays, because its value is unsized.
fn borrowed(root: Node<'_>, n: Node<'_>, out: &mut Output) {
    let (Some(path), Some(g)) = (first(n), child(n, N::TokenTree)) else {
        return;
    };
    let name = src(path).rsplit("::").next().unwrap_or_default();
    let position = match name {
        // The driver gives no finding in `panic!` of Rust 2021 and later, which expands twice (wiremock).
        "format" | "print" | "println" | "eprint" | "eprintln" | "format_args" | "todo" | "unimplemented" => 0,
        "write" | "writeln" | "assert" | "debug_assert" => 1,
        "assert_eq" | "assert_ne" | "debug_assert_eq" | "debug_assert_ne" => 2,
        _ => return,
    };
    if slice(n, path.range().end..g.range().start).trim() != "!" {
        return;
    }
    let Some(tree) = g.parse_expression() else { return };
    let parts: Vec<_> = tree.root().child_nodes().collect();
    let Some(literal) = parts.get(position).filter(|l| l.kind() == N::Literal) else {
        return;
    };
    let values = parts.get(position + 1..).unwrap_or_default();
    // A named argument `name = value` also has its position.
    let named: Vec<_> = values
        .iter()
        .map(|v| match binary(*v) {
            Some([k, o, _]) if src(o) == "=" && identifier(k) => src(k),
            _ => "",
        })
        .collect();
    let Some(list) = placeholders(src(*literal), &named) else {
        return;
    };
    let base = g.range().start;
    for (k, value) in values.iter().enumerate() {
        let value = match binary(*value) {
            Some([key, o, v]) if src(o) == "=" && identifier(key) => v,
            _ => *value,
        };
        let uses: Vec<_> = list.iter().filter(|(i, _)| *i == Some(k)).collect();
        let [(_, format)] = uses.as_slice() else { continue };
        if *format == Trait::Other {
            continue;
        }
        let mut peeled = value;
        while peeled.kind() == N::Prefix
            && src(peeled).starts_with('&')
            && let Some(inner) = arg(peeled)
        {
            peeled = inner;
        }
        // A field of this file with an unsized type, such as `ron: str`, also keeps it (ron).
        let field = src(peeled).rsplit_once('.').map(|(_, f)| f.trim());
        let unsized_field = field.is_some_and(|f| {
            nodes(root, N::Field).any(|x| {
                super::name(x) == Some(f)
                    && child(x, N::Type).is_some_and(|t| {
                        let t = src(t);
                        t == "str" || t.starts_with("dyn ") || t.starts_with('[') && !t.contains(';')
                    })
            })
        });
        let unsized_value = unsized_field
            || peeled.kind() == N::Prefix && src(peeled).starts_with('*')
            || peeled.kind() == N::Postfix
                && src(peeled).ends_with(']')
                && arg(peeled).is_some_and(|i| i.kind() == N::Range);
        if peeled.range() == value.range() || unsized_value {
            continue;
        }
        out.add(
            "clippy::useless_borrows_in_formatting",
            format!("redundant reference in `{name}!` argument"),
            base + value.range().start..base + value.range().end,
        )
        .replace(MACHINE, src(peeled).to_owned());
    }
}

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for f in items(root) {
        for n in f.descendants().filter(|n| n.kind() == N::Expression) {
            borrowed(root, n, out);
            let (Some(path), Some(g)) = (first(n), child(n, N::TokenTree)) else {
                continue;
            };
            if !matches!(src(path), "format" | "println") {
                continue;
            }
            let Some(tree) = g.parse_expression() else { continue };
            let (Some(literal), Some(v)) = (first(tree.root()), arg(tree.root())) else {
                continue;
            };
            let base = g.range().start;
            let s = src(literal);
            let Some((i, j)) = s.find('{').zip(s.find('}')).filter(|(i, j)| i < j) else {
                continue;
            };
            let start = base + literal.range().start;
            let field = start + i..start + j + 1;
            let a = base + v.range().start..base + v.range().end;
            match (s.get(i..=j), src(path)) {
                (Some("{}"), "format") => {
                    if src(v).starts_with("format!(") {
                        out.add(
                            "clippy::format_in_format_args",
                            "`format!` in `format!` args",
                            n.range(),
                        );
                    } else if let Some(x) = method(v, "to_string") {
                        out.add(
                            "clippy::to_string_in_format_args",
                            "`to_string` applied to a type that implements `Display` in `format!` args",
                            base + x.range().end..a.end,
                        )
                        .replace(MACHINE, "");
                    }
                }
                (Some("{:p}"), _) => {
                    out.add("clippy::pointer_format", "pointer formatting detected", field);
                }
                (Some("{:?}"), "println") if ty(f, src(v)) == Some("&std::path::Path") => {
                    out.add(
                        "clippy::unnecessary_debug_formatting",
                        "unnecessary `Debug` formatting in `println!` args",
                        a,
                    );
                }
                (Some(spec), _) if spec.starts_with("{:") && src(v).starts_with("format_args!(") => {
                    // Both alternatives replace the same formatting operation in different ways.
                    out.add(
                        "clippy::unused_format_specs",
                        "format specifiers have no effect on `format_args!()`",
                        field,
                    );
                }
                _ => {}
            }
            if src(g).ends_with(",)") {
                let end = g.range().end - 1;
                out.add(
                    "clippy::unnecessary_trailing_comma",
                    "unnecessary trailing comma",
                    end - 1..end,
                )
                .replace(MACHINE, "");
            }
        }
    }
}
