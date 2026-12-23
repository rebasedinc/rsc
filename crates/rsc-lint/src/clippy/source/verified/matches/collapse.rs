//! `collapsible_match`: a `match` or an `if let` on a name of the pattern around it, which that pattern can hold, and an
//! `if` that can be the guard of its arm.

use super::*;
use maps::Use;

const RULE: &str = "clippy::collapsible_match";

/// An arm of a `match`, or an `if let`, with the body for the other values.
struct Outer<'a> {
    kind: &'static str,
    scrutinee: Node<'a>,
    pattern: Node<'a>,
    guard: Option<Node<'a>>,
    then: Node<'a>,
    other: Option<Node<'a>>,
}

/// Check each arm of a `match` with an arm for all other values.
pub(super) fn matched<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    let (Some(scrutinee), Some(arms)) = (first(n), maps::arms(n)) else {
        return;
    };
    let rest: Vec<_> = arms.iter().map(|a| catches(body, a)).collect();
    let Some(other) = rest.iter().rposition(|r| *r).map(|i| &arms[i]) else {
        return;
    };
    // A guard sends more values to the arms below, so each of these must do what the `else` of the `if` does.
    let last = rest.iter().rposition(|r| !r).unwrap_or(0);
    let open = other.pattern.is_some_and(|p| irrefutable(body, p));
    for (i, arm) in arms.iter().enumerate() {
        let Some(pattern) = arm.pattern else { continue };
        let outer = Outer {
            kind: "match",
            scrutinee,
            pattern,
            guard: arm.guard,
            then: arm.body,
            other: Some(other.body),
        };
        nested(body, &outer, out);
        if open && i >= last {
            conditional(body, &outer, out);
        }
    }
}

/// Check an `if let`.
pub(super) fn tested<'a>(
    body: &Body<'_, '_, 'a>,
    [pattern, scrutinee, then]: [Node<'a>; 3],
    other: Option<Node<'a>>,
    out: &mut Output,
) {
    let outer = Outer {
        kind: "if let",
        scrutinee,
        pattern,
        guard: None,
        then,
        other,
    };
    nested(body, &outer, out);
}

/// A `match` or an `if let` on a name of the pattern.
fn nested<'a>(body: &Body<'_, '_, 'a>, outer: &Outer<'a>, out: &mut Output) {
    let n = unwrapped(sole(outer.then));
    let Some((kind, value, pattern, other)) = inside(body, n) else {
        return;
    };
    let (mut at, mut lent) = (unwrapped(value), false);
    // Each step enters a child, so the depth of the tree bounds the loop.
    while let Some((operator, operand)) = prefix(at) {
        if !matches!(operator, "&" | "&mut") && !(operator == "*" && borrowed(body, outer, operand)) {
            return;
        }
        (at, lent) = (unwrapped(operand), true);
    }
    let locals = body.typed.locals();
    let Some(index) = locals.at(at.range().start).filter(|_| identifier(at)) else {
        return;
    };
    let mut names = bound(outer.pattern).into_iter();
    let Some((name, part)) = names.find(|(name, _)| locals.at(name.start) == Some(index)) else {
        return;
    };
    // The name of one alternative stands in each other one too.
    let alternative = |p: Node<'a>| p.range().start <= name.start && word(p, "|");
    let used = |r: Span| locals.within(r).any(|(_, i)| i == index);
    if nodes(outer.pattern, N::Pattern).any(alternative)
        || !nestable(body.minor, pattern)
        || !agree(body, outer.other, other)
        || outer.guard.is_some_and(|g| used(g.range()))
        || used(value.range().end..n.range().end)
    {
        return;
    }
    let message = format!("this `{kind}` can be collapsed into the outer `{}`", outer.kind);
    let hit = out.add(RULE, message, body.span(n));
    hit.also(part.range()).also(held(pattern).range());
    if lent {
        hit.also(outer.scrutinee.range());
    }
}

/// The kind, the value, the pattern and the other body of an `if let`, or of a `match` with one arm for all other values.
fn inside<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>) -> Option<(&'static str, Node<'a>, Node<'a>, Option<Node<'a>>)> {
    if let Some((test, _, no)) = branches(n) {
        return (test.kind() == N::Let).then_some(("if let", arg(test)?, first(test)?, no));
    }
    if n.kind() != N::Expression || !word(n, "match") {
        return None;
    }
    let arms = maps::arms(n)?;
    let [a, b] = arms.as_slice() else { return None };
    let (then, other) = if catches(body, b) { (a, b) } else { (b, a) };
    (catches(body, other) && then.guard.is_none()).then_some(("match", first(n)?, then.pattern?, Some(other.body)))
}

/// Whether a value is a reference: by its type, or by the `&` in the value of the outer `match`.
fn borrowed<'a>(body: &Body<'_, '_, 'a>, outer: &Outer<'a>, n: Node<'a>) -> bool {
    let given = || {
        let index = body.typed.locals().at(n.range().start).filter(|_| identifier(n))?;
        let name = &body.typed.locals().get(index)?.name;
        let (_, part) = bound(outer.pattern).into_iter().find(|(r, _)| r == name)?;
        prefix(unwrapped(given(body, outer.pattern, part, outer.scrutinee)?))
    };
    match body.typed.ty(n) {
        Some(ty) => ty.is_ref(),
        None => given().is_some_and(|(o, _)| o.starts_with('&')),
    }
}

/// Whether both bodies for the other values do the same. No body does the same as an empty one.
fn agree<'a>(body: &Body<'_, '_, 'a>, a: Option<Node<'a>>, b: Option<Node<'a>>) -> bool {
    let empty = |n: Node<'_>| matches!(n.kind(), N::Block | N::Aggregate) && n.child_nodes().next().is_none();
    match (a, b) {
        (None, None) => true,
        (Some(n), None) | (None, Some(n)) => empty(n),
        (Some(a), Some(b)) => {
            let names = |n| uses(body, n).into_iter().map(|(_, name)| name).collect::<Vec<_>>();
            // The pinned comparison reads the value of a constant, also in a block.
            let same =
                |a: Node<'_>, b: Node<'_>| constant(a) && constant(b) && equal::code(maps::plain(a), maps::plain(b));
            equal::matching(a, b, &same) && names(a) == names(b)
        }
    }
}

/// An `if` that is the only expression of its arm.
fn conditional<'a>(body: &Body<'_, '_, 'a>, outer: &Outer<'a>, out: &mut Output) {
    let whole = sole(outer.then);
    let n = unwrapped(whole);
    let Some((test, yes, no)) = branches(n) else { return };
    // The condition of a guard moves and changes no local.
    let locals = body.typed.locals();
    let shared = |(at, index): (Span, usize)| {
        locals.get(index).is_some_and(|l| test.range().contains(&l.name.start))
            || maps::usage(body.typed, test, &at) == Use::Shared
    };
    if matches!(test.kind(), N::Let | N::LetChain)
        || !agree(body, outer.other, no)
        || !locals.within(test.range()).all(shared)
    {
        return;
    }
    let then = outer.then.range();
    let end = outer.guard.map_or_else(|| outer.pattern.range().end, |g| g.range().end);
    let start = n.range().start;
    let mut parts = vec![(yes.range().start..yes.range().start, "=> ".to_owned())];
    if outer.then.kind() == N::Block {
        if !slice(n, then.start + 1..whole.range().start).trim().is_empty() {
            return;
        }
        let text = slice(n, then.start..then.end - 1);
        // The text after a line comment stays on the next line.
        let comment = outer.then.children().filter_map(comment).last();
        let line =
            comment.filter(|c| slice(n, c.clone()).starts_with("//") && text.trim_end().len() == c.end - then.start);
        let close = if line.is_some() {
            then.end - 1
        } else {
            then.start + text.trim_end().len()
        };
        parts.push((end..then.start + 1, String::new()));
        parts.push((close..then.end, String::new()));
        if whole.range() != n.range() {
            parts.push((whole.range().start..start, String::new()));
        }
    } else {
        parts.push((end..start, " ".to_owned()));
    }
    if whole.range() != n.range() {
        parts.push((n.range().end..whole.range().end, String::new()));
    }
    let mut enclose = |n: Node<'a>| {
        if op(n, "||").is_some() && bare(n).range() == n.range() {
            parts.push((start_of(n), "(".to_owned()));
            parts.push((end_of(n), ")".to_owned()));
        }
    };
    if let Some(guard) = outer.guard.and_then(one) {
        enclose(guard);
    }
    enclose(test);
    if outer.guard.is_some() {
        parts.push((start..start + 2, "&&".to_owned()));
    }
    if let Some(no) = no {
        parts.push((yes.range().end..no.range().end, String::new()));
    }
    out.add(RULE, "this `if` can be collapsed into the outer `match`", body.span(n))
        .parts(MACHINE, parts);
}
