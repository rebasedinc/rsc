//! The pinned `identity_op`: an operation that gives one of its operands, such as `x + 0`.

use super::*;

pub(super) fn check<'a>(body: &Body<'_, '_, 'a>, o: &Operation<'a>, out: &mut Output) {
    let ([a, b], typed) = ([o.left, o.right], body.typed);
    // `Default::default()` takes its type from the place of the operation.
    let elided = |n: Node<'a>| {
        let owner = first(peeled(n)).map(defaults::words).filter(|names| names.len() == 2);
        owner.is_some_and(|names| match typed.named(n.range().start, &names[..1], false) {
            Some(rsc_resolve::Named::Local(file, start)) => {
                body.exports.definition(file, start).is_some_and(|i| word(i, "trait"))
            }
            Some(rsc_resolve::Named::Free) => names[0] == "Default",
            _ => false,
        })
    };
    let ty = match [a, b].map(|n| typed.number(n)) {
        [Some(_), Some(_)] => numbers(body, [a, b]).map(|[ty, _]| ty),
        [Some(ty), None] if elided(b) && typed.expected(o.node).is_some() => Some(ty),
        [None, Some(ty)] if elided(a) && typed.expected(o.node).is_some() => Some(ty),
        _ => None,
    };
    let Some(ty) = ty.filter(|t| integral(t)) else { return };
    let value = |n| typed.evaluated(n, closed(ty)).filter(|_| typed.fixed(n));
    let is = |n, number: &Value| value(n).is_some_and(|v| v.peeled() == *number);
    let [zero, one] = [0, 1].map(Value::Integer);
    let ones = match typed.limits(&Ty::Std(ty, Vec::new())) {
        Some((0, most)) => Value::from(most),
        _ => Value::Integer(-1),
    };
    let size = |n| match value(n)? {
        Value::Integer(n) => Some(n.unsigned_abs()),
        Value::Large(n) => Some(n),
        _ => None,
    };
    let kept = match o.sign {
        "<<" if is(a, &one) => return,
        "+" | "|" | "^" if is(a, &zero) => b,
        "+" | "|" | "^" | "-" | "<<" | ">>" if is(b, &zero) => a,
        "*" if is(a, &one) => b,
        "*" | "/" if is(b, &one) => a,
        "&" if is(a, &ones) => b,
        "&" if is(b, &ones) => a,
        "%" if size(a).zip(size(b)).is_some_and(|(a, b)| a < b) => a,
        _ => return,
    };
    let operand = if o.sign == "%" { kept } else { peeled(kept) };
    let star = if typed.ty(operand).is_some_and(|t| t.is_ref()) {
        "*"
    } else {
        ""
    };
    let text = format!("{star}{}", src(operand));
    out.add("clippy::identity_op", "this operation has no effect", o.span.clone())
        .replace(
            MACHINE,
            if o.sign != "%" && grouped(body, o.node, kept) {
                format!("({text})")
            } else {
                text
            },
        );
}

/// The operand under each `&`.
pub(super) fn peeled(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    while let Some((_, value)) = prefix(unwrapped(n)).filter(|(o, _)| o.starts_with('&')) {
        n = value;
    }
    n
}

/// Whether the kept operand needs parentheses in the place of the operation. A block, an `if`, a `match` or a loop at the
/// start of a statement would end the statement.
fn grouped<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, kept: Node<'a>) -> bool {
    let statement = |p: Node<'a>| p.kind() == N::Statement && !word(p, "let");
    let mut at = unwrapped(kept);
    if at.kind() == N::Binary {
        match body.around(n).next() {
            Some(p) if statement(p) => {}
            // A value of a `let`, of a field and of an arm stands alone.
            Some(p) => {
                let arm = word(p, "match") && first(p).is_some_and(|v| v.range().end <= n.range().start);
                return !arm && !matches!(p.kind(), N::Statement | N::Field | N::Item);
            }
            None => return false,
        }
        while let Some([left, _, _]) = binary(at) {
            at = unwrapped(left);
        }
    }
    let ends = ["if", "match", "loop", "unsafe"].iter().any(|w| word(at, w));
    if at.kind() != N::Block && !(at.kind() == N::Expression && ends) {
        return false;
    }
    let mut left = n;
    for p in body.around(n) {
        let leads = match p.kind() {
            N::Binary => first(p).is_some_and(|a| unwrapped(a).range() == left.range()),
            N::Prefix => !src(p).starts_with('&'),
            _ => false,
        };
        if !leads {
            return statement(p);
        }
        left = p;
    }
    false
}
