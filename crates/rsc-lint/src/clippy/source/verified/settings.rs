use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, disallowed: &[&str], minor: u32, complexity: usize) {
    for f in functions(root) {
        for n in f.descendants() {
            let s = src(n);
            if n.kind() == N::Expression && s.starts_with("println!(") && disallowed.contains(&"std::println") {
                out.add(
                    "clippy::disallowed_macros",
                    "use of a disallowed macro `std::println`",
                    n.range(),
                );
            }
            if n.kind() == N::Postfix {
                if let Some(key) = s.strip_suffix(".start")
                    && ty(f, key).is_some_and(|t| t.starts_with("std::ops::Range<"))
                    && disallowed.contains(&"std::ops::Range::start")
                {
                    out.add(
                        "clippy::disallowed_fields",
                        "use of a disallowed field `std::ops::Range::start`",
                        n.range().end - 5..n.range().end,
                    );
                }
                if method(n, "sum").is_some()
                    && disallowed.contains(&"std::iter::Iterator::sum")
                    && let Some(r) = token(n, "sum")
                {
                    out.add(
                        "clippy::disallowed_methods",
                        "use of a disallowed method `std::iter::Iterator::sum`",
                        r,
                    );
                }
                if let Some(v) = method(n, "is_some_and")
                    && minor < 70
                    && ty(f, src(v)).is_some_and(|t| t.starts_with("Option<"))
                {
                    out.add("clippy::incompatible_msrv",format!("current MSRV (Minimum Supported Rust Version) is `1.{minor}.0` but this item is stable since `1.70.0`"),v.range().end+1..n.range().end);
                }
            }
            if n.kind() == N::Path
                && s.starts_with("std::collections::HashMap::<")
                && s.ends_with("::new")
                && disallowed.contains(&"std::collections::HashMap")
            {
                out.add(
                    "clippy::disallowed_types",
                    "use of a disallowed type `std::collections::HashMap`",
                    n.range().start..n.range().end - 5,
                );
            }
        }
        if let Some(score) = cognitive(f)
            && score > complexity
            && let Some(r) = ident(f)
        {
            out.add(
                "clippy::cognitive_complexity",
                format!("the function has a cognitive complexity of ({score}/{complexity})"),
                r,
            );
        }
    }
}

// The score of the pinned rule: one, and one for each `if`, `while`, `for`, `?`, `.await` and `match` with two or more
// arms, and for each match guard. The returns lower it: each one in a function that returns a `Result`, else half of
// them. A `?` holds a return. A closure and an inner item keep their own score. Each other macro can hold more.
fn cognitive(f: Node<'_>) -> Option<usize> {
    let body = child(f, N::Block)?;
    if word(f, "async") {
        return None;
    }
    let skipped: Vec<Span> = body
        .descendants()
        .filter(|n| closure(*n) || n.kind() == N::Item)
        .map(|n| n.range())
        .collect();
    let (mut score, mut returns) = (1, 0);
    for n in body.descendants().filter(|n| {
        !skipped
            .iter()
            .any(|r| r.start <= n.range().start && n.range().end <= r.end)
    }) {
        let text = src(n);
        match n.kind() {
            N::Expression if word(n, "match") => {
                let guards = n
                    .children()
                    .filter(|c| matches!(c, Element::Token(Kind::Keyword, r) if slice(n, r.clone()) == "if"))
                    .count();
                let arms = n.child_nodes().count().saturating_sub(1 + guards) / 2;
                score += usize::from(arms > 1) + guards;
            }
            N::Expression if word(n, "if") || word(n, "while") || word(n, "for") => score += 1,
            N::Expression if word(n, "return") => returns += 1,
            N::Expression if child(n, N::TokenTree).is_some() => {
                let tokens = child(n, N::TokenTree)?;
                if tokens
                    .tokens()
                    .any(|(_, r)| matches!(slice(tokens, r), "?" | "if" | "match" | "return" | "await"))
                {
                    return None;
                }
                score += match called(n)? {
                    "assert" | "assert_eq" | "assert_ne" | "matches" => 1,
                    "debug_assert" | "debug_assert_eq" | "debug_assert_ne" => 2,
                    "print" | "println" | "eprint" | "eprintln" | "format" | "format_args" | "write" | "writeln"
                    | "vec" | "panic" | "unreachable" | "todo" | "unimplemented" => 0,
                    _ => return None,
                };
            }
            N::Postfix if text.ends_with('?') => {
                score += 1;
                returns += 1;
            }
            N::Postfix if text.ends_with(".await") => score += 1,
            _ => {}
        }
    }
    let result = child(f, N::Type).is_some_and(|t| src(t).split('<').next().is_some_and(|p| p.ends_with("Result")));
    let adjust = if result { returns } else { returns / 2 };
    Some(if score >= adjust { score - adjust } else { score })
}
