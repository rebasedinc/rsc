//! `match_like_matches_macro`: a `match` or an `if let` that gives `true` or `false`, which `matches!` can replace.

use super::*;

pub(super) const RULE: &str = "clippy::match_like_matches_macro";

/// Check a `match`: the last arm is `_`, and each other arm gives the opposite `bool`. Only the first of two arms can have
/// a guard. The answer tells whether the match has this form.
pub(super) fn matched(
    function: Node<'_>,
    body: Option<&Body<'_, '_, '_>>,
    m: &Match<'_>,
    on: On<'_>,
    out: &mut Output,
) -> bool {
    let [front, middle @ .., last] = m.arms.as_slice() else {
        return false;
    };
    let Some(yes) = constant(front.body).filter(|yes| constant(last.body) == Some(!yes)) else {
        return false;
    };
    let binds = |g: Node<'_>| one(g).is_none_or(|v| matches!(v.kind(), N::Let | N::LetChain));
    let two = middle.is_empty() && !front.guard.is_some_and(binds);
    let tests = || std::iter::once(front).chain(middle);
    if !two && !tests().all(|a| !a.marked && a.guard.is_none() && constant(a.body) == Some(yes)) {
        return false;
    }
    let patterns: Vec<_> = tests().filter_map(|a| a.pattern).collect();
    if last.pattern.map(src) != Some("_") || patterns.iter().any(|p| full(*p) && on(REDUNDANT, *p)) || commented(m.node)
    {
        return false;
    }
    let mut pattern = patterns.into_iter().map(src).collect::<Vec<_>>().join(" | ");
    if let Some(guard) = front.guard {
        pattern.push_str(" if ");
        pattern.push_str(src(guard));
    }
    let text = matches(yes, m.scrutinee, &pattern, body);
    out.add(
        RULE,
        "match expression looks like `matches!` macro",
        references::spanned(function, m.node),
    )
    .replace(REVIEW, text);
    true
}

/// Check `if let P = v { true } else { false }`.
pub(super) fn tested<'a>(
    function: Node<'a>,
    body: Option<&Body<'_, '_, 'a>>,
    n: Node<'a>,
    [pattern, value, yes, no]: [Node<'a>; 4],
    on: On<'_>,
    out: &mut Output,
) {
    let (Some(yes), Some(no)) = (constant(yes), constant(no)) else {
        return;
    };
    if yes == no || full(pattern) && on(REDUNDANT, pattern) || commented(n) {
        return;
    }
    let text = matches(yes, value, src(pattern), body);
    // The `else` part of another `if` needs its block.
    let text = if maps::otherwise(function, n) {
        format!("{{ {text} }}")
    } else {
        text
    };
    out.add(
        RULE,
        "`if let .. else` expression looks like `matches!` macro",
        references::spanned(function, n),
    )
    .replace(REVIEW, text);
}

// `matches!(value, pattern)`, or its negation. A borrow of a reference goes.
fn matches(yes: bool, value: Node<'_>, pattern: &str, body: Option<&Body<'_, '_, '_>>) -> String {
    let borrowed = prefix(bare(value))
        .filter(|(operator, _)| matches!(*operator, "&" | "&mut"))
        .map(|(_, v)| v)
        .filter(|v| body.and_then(|b| b.typed.ty(*v)).is_some_and(|ty| ty.is_ref()));
    let not = if yes { "" } else { "!" };
    format!("{not}matches!({}, {pattern})", src(borrowed.unwrap_or(value)))
}

// The value of `true` or `false`, also as the only content of a block.
fn constant(n: Node<'_>) -> Option<bool> {
    boolean(src(unwrapped(if n.kind() == N::Block { inner(n)? } else { n })))
}

// The pattern `Some(_)`.
fn full(p: Node<'_>) -> bool {
    first(p).is_some_and(|path| src(path) == "Some") && arg(p).is_some_and(|x| src(x) == "_")
}
