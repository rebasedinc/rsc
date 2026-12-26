use super::*;

pub(super) const ROWS: &[Row] = &[Row(
    &["clippy::cognitive_complexity"],
    Check::Node(&[Form::Fn], complexity),
)];

fn complexity<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let limit = cx.limit("cognitive-complexity-threshold");
    if cx.outer.is_none()
        && let Some(score) = cognitive(f).filter(|score| *score > limit)
        && let Some(r) = ident(f)
    {
        out.add(
            "clippy::cognitive_complexity",
            format!("the function has a cognitive complexity of ({score}/{limit})"),
            r,
        );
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
        match form(n) {
            Form::Match => {
                let guards = n
                    .children()
                    .filter(|c| matches!(c, Element::Token(Kind::Keyword, r) if slice(n, r.clone()) == "if"))
                    .count();
                let arms = n.child_nodes().count().saturating_sub(1 + guards) / 2;
                score += usize::from(arms > 1) + guards;
            }
            Form::If | Form::While | Form::For => score += 1,
            Form::Jump if word(n, "return") => returns += 1,
            Form::Macro => {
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
            Form::Try => {
                score += 1;
                returns += 1;
            }
            Form::Member if word(n, "await") => score += 1,
            _ => {}
        }
    }
    let result = child(f, N::Type).is_some_and(|t| src(t).split('<').next().is_some_and(|p| p.ends_with("Result")));
    let adjust = if result { returns } else { returns / 2 };
    Some(if score >= adjust { score - adjust } else { score })
}
