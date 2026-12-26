//! The pinned rule `unused_io_amount`: a `read` or a `write` whose number of bytes the code drops.

use super::*;
use rsc_analysis::Typed;

/// The methods of a result that the pinned rule goes through.
const RESULTS: [&str; 9] = [
    "expect",
    "is_err",
    "is_ok",
    "ok",
    "or",
    "or_else",
    "unwrap",
    "unwrap_or",
    "unwrap_or_else",
];

pub(super) const ROWS: &[Row] = &[Row("unused_io_amount", Check::Body(&[Form::Statement], dropped))];

fn dropped<'a>(body: &Body<'a>, s: Node<'a>, out: &mut Output) {
    let block = body.parents(s).next().filter(|b| b.kind() == N::Block);
    let (Some(block), Some(e)) = (block, s.child_nodes().last()) else {
        return;
    };
    // The value of the block can go to its user. Only its branches drop the amount.
    let last = block.child_nodes().last().is_some_and(|l| l.range() == s.range());
    if !word(s, "let") && (word(s, ";") || last && matches!(form(unwrapped(e)), Form::If | Form::Match)) {
        check(body, e, out);
    }
}

fn check(body: &Body<'_>, e: Node<'_>, out: &mut Output) {
    const RULE: &str = "clippy::unused_io_amount";
    let inner = unwrapped(e);
    if let Some((condition, _, _)) = branches(inner) {
        if condition.kind() == N::Let
            && child(condition, N::Pattern).is_some_and(|p| ignores(body.typed, p))
            && let Some(message) = condition.child_nodes().last().and_then(|v| amount(body, v))
        {
            out.add(RULE, message, condition.range());
        }
    } else if form(inner) == Form::Match {
        let Some(value) = first(inner) else { return };
        let Some([a, b]) = maps::arms(inner).and_then(|all| <[_; 2]>::try_from(all).ok()) else {
            return;
        };
        // An arm that panics or that has a guard handles the result.
        let used = |arm: &maps::Arm<'_>| {
            arm.guard.is_some() || matches!(called(unblocked(arm.body)), Some("panic" | "unreachable"))
        };
        if used(&a) || used(&b) {
            return;
        }
        for (ok, error) in [(a.pattern, b.pattern), (b.pattern, a.pattern)] {
            if ok.is_some_and(|p| ignores(body.typed, p))
                && error
                    .and_then(|p| part(body.typed, p, "Err"))
                    .is_some_and(|e| src(e) != "..")
                && let Some(message) = amount(body, value)
            {
                out.add(RULE, message, value.range());
            }
        }
    } else if let Some(message) = amount(body, inner) {
        out.add(RULE, message, e.range());
    }
}

// `Ok(_)` or `Ok(..)`.
fn ignores(typed: &Typed<'_>, p: Node<'_>) -> bool {
    part(typed, p, "Ok").is_some_and(|v| matches!(src(v), "_" | ".."))
}

// The only part of a pattern of this variant.
fn part<'p>(typed: &Typed<'_>, p: Node<'p>, variant: &str) -> Option<Node<'p>> {
    let mut parts = p.child_nodes();
    let (Some(path), Some(part), None) = (parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    (part.kind() == N::Pattern && typed.variant(path) == Some(variant)).then_some(part)
}

// The message for an expression that gives only the result of a `read` or a `write`.
fn amount(body: &Body<'_>, e: Node<'_>) -> Option<&'static str> {
    let mut e = unwrapped(e);
    while form(e) == Form::Match {
        e = unwrapped(first(e)?);
    }
    if form(e) == Form::Try {
        e = unwrapped(first(e)?);
    } else if word(e, "await") {
        // The pinned rule reads the call of a future only below another call or `?`.
        return None;
    }
    while method_name(e).is_some_and(|m| RESULTS.contains(&m)) {
        e = unwrapped(e.method_receiver()?);
    }
    if e.kind() == N::Postfix && word(e, "await") {
        e = unwrapped(first(e)?);
    }
    let method = method_name(e)?;
    let (path, message) = match method {
        "read" | "read_vectored" => ("io::Read", "read amount is not handled"),
        "write" | "write_vectored" => ("io::Write", "written amount is not handled"),
        _ => return None,
    };
    // An implementation of these traits knows more about its calls.
    let types = body.typed.types();
    let own = body.cx.parents(body.function).next().filter(|i| form(*i) == Form::Impl);
    let known = own.is_some_and(|i| {
        ["io::Read", "io::Write"]
            .iter()
            .any(|t| types.of_trait(body.file, i, t))
    });
    (!known && body.typed.selects(e, &format!("{path}::{method}"))).then_some(message)
}
