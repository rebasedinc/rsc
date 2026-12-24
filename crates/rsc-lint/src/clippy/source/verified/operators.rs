//! The pinned `operators` pass: the rules on a binary operator, an assignment and a negation, in the order of that pass.
//! A rule stays silent when the types of the function do not show a fact that it needs.

use super::body::Body;
use super::comparisons::dereferenced;
use super::references::{layers, prefix};
use super::*;
use rsc_analysis::{INTEGERS, Ty, Value, operation};

mod arithmetic;
mod assignments;
mod comparisons;
mod constants;
mod identity;

/// A binary expression.
struct Operation<'a> {
    node: Node<'a>,
    left: Node<'a>,
    sign: &'a str,
    right: Node<'a>,
    /// The range that the driver reports, with the parentheses around the expression.
    span: Span,
}

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, config: &ClippyConfig, minor: u32, out: &mut Output) {
    for (function, block) in bodies(root) {
        let found: Vec<_> = block
            .descendants_pruned(|k| k == N::Item)
            .filter(|n| matches!(n.kind(), N::Binary | N::Postfix | N::Prefix) || called(*n).is_some())
            .collect();
        let Some(typed) = exports.typed(function).filter(|_| !found.is_empty()) else {
            continue;
        };
        let body = Body {
            root,
            function,
            typed: &typed,
            exports,
            config,
            minor,
        };
        for n in found {
            check(&body, n, out);
        }
    }
}

fn check<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    arithmetic::risky(body, n, out);
    let Some([left, operator, right]) = binary(n) else {
        comparisons::asserted(body, n, out);
        arithmetic::floating_point(body, n, out);
        return;
    };
    let o = Operation {
        node: n,
        left,
        sign: src(operator),
        right,
        span: body.span(n),
    };
    if o.sign == "=" {
        return assignments::assigned(body, &o, out);
    }
    if equal::assigns(operator) {
        return assignments::compound(body, &o, out);
    }
    if o.sign == "as" {
        return;
    }
    constants::extreme(body, &o, out);
    // The operator of `!m!(1)` comes from the source, and its operand from the macro.
    let expanded = |n| prefix(unwrapped(n)).is_some_and(|(o, v)| !o.starts_with('&') && called(unwrapped(v)).is_some());
    if !expanded(left) && !expanded(right) {
        comparisons::same(body, &o, out);
        comparisons::borrowed(body, &o, out);
    }
    constants::erased(body, &o, out);
    identity::check(body, &o, out);
    constants::upcast(body, &o, out);
    arithmetic::lazy(body, &o, out);
    arithmetic::midpoint(body, &o, out);
    arithmetic::multiple(body, &o, out);
    arithmetic::lowest(body, &o, out);
    arithmetic::decimal(body, &o, out);
    arithmetic::floating_point(body, n, out);
    constants::masked(body, &o, out);
    constants::verbose(body, &o, out);
    comparisons::doubled(body, &o, out);
    constants::paired(body, &o, out);
    arithmetic::subsecond(body, &o, out);
    comparisons::difference(body, &o, out);
    arithmetic::divided(body, &o, out);
    comparisons::owned(body, &o, out);
    comparisons::floats(body, &o, out);
    arithmetic::remainder(body, &o, out);
    arithmetic::rounded(body, &o, out);
}

/// The types of two numbers, also behind references. An open one, such as a literal, takes the type of the other one.
fn numbers(body: &Body<'_, '_, '_>, [a, b]: [Node<'_>; 2]) -> Option<[&'static str; 2]> {
    let (a, b) = (body.typed.number(a)?, body.typed.number(b)?);
    let open = |ty: &str| ty.starts_with('{');
    Some([if open(a) { b } else { a }, if open(b) { a } else { b }])
}

fn integral(ty: &str) -> bool {
    ty == "{integer}" || INTEGERS.contains(&ty)
}

fn floating(ty: &str) -> bool {
    ty.starts_with('f') || ty == "{float}"
}

/// The name of a type that is not open.
fn closed(ty: &'static str) -> Option<&'static str> {
    Some(ty).filter(|t| !t.starts_with('{'))
}

/// The operator of the same comparison with its sides exchanged.
fn turned(sign: &str) -> &str {
    match sign {
        "<" => ">",
        ">" => "<",
        "<=" => ">=",
        ">=" => "<=",
        sign => sign,
    }
}

/// Whether a number can be a constant whose value is unknown here: it names no local and no constant parameter, and it
/// holds no call and no cast.
fn hidden(body: &Body<'_, '_, '_>, n: Node<'_>) -> bool {
    let read = |c: Node<'_>| match c.kind() {
        N::Path => {
            let local = src(c) == "self" || body.typed.locals().at(c.range().start).is_some();
            !local && body.typed.generic(c).is_none()
        }
        N::Binary => binary(c).is_none_or(|[_, o, _]| src(o) != "as"),
        N::Postfix => !src(c).ends_with([')', '?']),
        N::Expression => false,
        _ => true,
    };
    body.typed.number(n).is_some() && n.descendants().all(read) && body.typed.evaluated(n, None).is_none()
}
