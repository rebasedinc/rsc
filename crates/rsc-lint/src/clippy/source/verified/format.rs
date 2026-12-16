use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for f in items(root) {
        for n in f.descendants().filter(|n| n.kind() == N::Expression) {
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
                    } else if let Some(val) = src(v).strip_prefix('&')
                        && ty(f, val).is_some()
                    {
                        out.add(
                            "clippy::useless_borrows_in_formatting",
                            "redundant reference in `format!` argument",
                            a,
                        )
                        .replace(MACHINE, val.to_owned());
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
