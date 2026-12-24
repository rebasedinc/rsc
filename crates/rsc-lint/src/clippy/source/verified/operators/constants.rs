//! The rules on a constant operand: an extreme value, a mask that decides a comparison, and an operation that is zero.

use super::*;
use std::cmp::Ordering;

/// The pinned `absurd_extreme_comparisons`: `x < 0` on an unsigned `x`.
pub(super) fn extreme(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let (a, b, strict) = match o.sign {
        "<" | "<=" => (o.left, o.right, o.sign == "<"),
        ">" | ">=" => (o.right, o.left, o.sign == ">"),
        _ => return,
    };
    // The types of both sides are equal, and no side is a reference.
    let sides = [a, b].map(|n| body.typed.ty(n));
    let ty = match numbers(body, [a, b]) {
        Some([ty, other]) if ty == other => ty,
        None if sides.iter().all(|t| *t == Some(Ty::Std("bool", Vec::new()))) => "bool",
        _ => return,
    };
    // The target decides the result of a cast between `usize` and a type of another size.
    let sized = |n: Node<'_>| {
        let cast = binary(unwrapped(n)).filter(|[_, o, _]| src(*o) == "as");
        let target = |t: &str| t.ends_with("size");
        cast.is_some_and(|[v, _, to]| body.typed.number(v).is_none_or(|v| target(v) != target(src(to))))
    };
    if sides.iter().flatten().any(Ty::is_ref) || sized(a) || sized(b) {
        return;
    }
    let limits = body.typed.limits(&Ty::Std(ty, Vec::new()));
    let end = |n| match (body.typed.evaluated(n, closed(ty))?, limits) {
        (Value::Truth(value), _) => Some(value),
        (Value::Integer(n), Some((least, _))) if n == least => Some(false),
        (Value::Integer(n), Some((_, most))) if u128::try_from(n) == Ok(most) => Some(true),
        (Value::Large(n), Some((_, most))) if n == most => Some(true),
        _ => None,
    };
    let absurd = match (end(a), end(b)) {
        (Some(true), _) | (_, Some(false)) => true,
        (None, None) => false,
        _ => !strict,
    };
    if absurd {
        out.add(
            "clippy::absurd_extreme_comparisons",
            "this comparison involving the minimum or maximum element for this type contains a case that is always \
             true or always false",
            o.span.clone(),
        );
    }
}

/// The bits of an integer. The sign of a negative number fills the bits above its type.
pub(super) fn bits(value: Value) -> Option<u128> {
    match value {
        Value::Integer(n) => Some(n.cast_unsigned()),
        Value::Large(n) => Some(n),
        _ => None,
    }
}

/// The pinned `bad_bit_mask` and `ineffective_bit_mask`: `x & 1 == 2` has one result, and `x | 1 > 3` does not need the
/// mask.
pub(super) fn masked(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let sides = [(o.left, o.right, o.sign), (o.right, o.left, turned(o.sign))];
    let found = sides.into_iter().find_map(|(value, limit, sign)| {
        let [a, bit, b] = binary(unwrapped(value)).filter(|[_, bit, _]| matches!(src(*bit), "&" | "|" | "^"))?;
        let [ty, _] = numbers(body, [a, b]).filter(|types| types.iter().all(|t| integral(t)))?;
        let bits = |n| bits(body.typed.evaluated(n, closed(ty))?);
        Some((sign, src(bit), ty, bits(limit)?, bits(b).or_else(|| bits(a))))
    });
    let Some((sign, bit, ty, limit, Some(mask))) = found else {
        return;
    };
    let signed = !ty.starts_with('u');
    // The result of the comparison, or none for a mask without an effect.
    let result = match (sign, bit) {
        ("==" | "!=" | "<" | "<=" | ">" | ">=", "&") if mask == 0 => {
            let order = if signed {
                0.cmp(&limit.cast_signed())
            } else {
                0.cmp(&limit)
            };
            Some(match sign {
                "==" => order.is_eq(),
                "!=" => order.is_ne(),
                "<" => order.is_lt(),
                "<=" => order.is_le(),
                ">" => order.is_gt(),
                _ => order.is_ge(),
            })
        }
        ("==" | "!=", "&") if mask & limit != limit => Some(sign == "!="),
        ("==" | "!=", "|") if mask | limit != limit => Some(sign == "!="),
        ("==" | "!=", _) => return,
        _ if signed => return,
        ("<" | ">=", "&") if mask < limit => Some(sign == "<"),
        ("<" | ">=", "|") if mask >= limit => Some(sign == ">="),
        ("<" | ">=", "^") if mask == 0 && limit == 0 => Some(sign == ">="),
        (">" | "<=", "&") if mask <= limit => Some(sign == "<="),
        (">" | "<=", "|") if mask > limit => Some(sign == ">"),
        ("<" | ">=", "|" | "^") if mask.checked_shr(limit.trailing_zeros()) == Some(0) => None,
        (">" | "<=", "|" | "^") if mask.unbounded_shr(limit.trailing_ones()) == 0 => None,
        _ => return,
    };
    let (rule, message) = match result {
        Some(true) => ("clippy::bad_bit_mask", "this comparison is always true"),
        Some(false) => ("clippy::bad_bit_mask", "this comparison is always false"),
        None => (
            "clippy::ineffective_bit_mask",
            "this comparison's result is unaffected by the bitwise operation",
        ),
    };
    out.add(rule, message, o.span.clone());
}

/// The pinned `verbose_bit_mask`: `x & 15 == 0`.
pub(super) fn verbose(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let least = body.config.integer("verbose-bit-mask-threshold").unwrap_or(1);
    if o.sign == "=="
        && arithmetic::literal(body, o.right) == Some(0)
        && let Some((value, mask)) = op(unwrapped(o.left), "&")
        && let Some(mask) = arithmetic::literal(body, mask).filter(|n| *n > least.into())
        && mask.leading_zeros() == mask.count_zeros()
    {
        out.add(
            "clippy::verbose_bit_mask",
            "bit mask could be simplified with a call to `trailing_zeros`",
            o.span.clone(),
        )
        .replace(
            REVIEW,
            format!("{}.trailing_zeros() >= {}", receiver(value), mask.count_ones()),
        );
    }
}

/// The pinned `erasing_op`: `x * 0`.
pub(super) fn erased(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let sides = [(o.left, o.right), (o.right, o.left)];
    let sides = match o.sign {
        "*" | "&" => &sides[..],
        "/" => &sides[..1],
        _ => return,
    };
    for (zero, other) in sides {
        if body.typed.integer(*zero) != Some(0) || !body.typed.fixed(*zero) {
            continue;
        }
        // A type of the crate can have an operator with another result.
        let kept = body.typed.number(*other).is_some() || {
            let result = body.exports.types.zip(operation(o.sign)).and_then(|(types, path)| {
                let other = body.typed.ty(*other)?;
                let mut numbers = INTEGERS.iter().map(|t| Ty::Std(t, Vec::new()));
                numbers.find_map(|n| {
                    let [a, b] = if zero.range() == o.left.range() {
                        [&n, &other]
                    } else {
                        [&other, &n]
                    };
                    Some(types.operated(a, path, b)? == other)
                })
            });
            result == Some(true)
        };
        if kept {
            out.add(
                "clippy::erasing_op",
                "this operation will always return zero. This is likely not the intended outcome",
                o.span.clone(),
            );
        }
    }
}

/// The pinned `invalid_upcast_comparisons`: `x as u32 > 300` for an `x: u8`. The pinned rule reads the values of `x` and
/// not the values that the cast gives, such as 4294967295 for `-1_i8 as u32`. A report needs the same result for both.
pub(super) fn upcast(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    if !operation(o.sign).is_some_and(|path| path.starts_with("cmp::")) {
        return;
    }
    let width = |(least, most): (i128, u128)| most.count_ones() + u32::from(least < 0);
    for (cast, limit, sign) in [(o.left, o.right, o.sign), (o.right, o.left, turned(o.sign))] {
        let limits = |n| body.typed.limits(&Ty::Std(closed(body.typed.number(n)?)?, Vec::new()));
        let Some([value, _, _]) = binary(unwrapped(cast)).filter(|[_, o, _]| src(*o) == "as") else {
            continue;
        };
        let (Some(from), Some(to)) = (limits(value), limits(cast)) else {
            continue;
        };
        let constant = body.typed.evaluated(limit, None).filter(|_| body.typed.fixed(limit));
        let Some(limit) = constant.filter(|v| bits(v.clone()).is_some() && width(from) != width(to)) else {
            continue;
        };
        let result = |ranges: &[(Value, Value)]| {
            if matches!(sign, "==" | "!=") {
                let inside = ranges.iter().any(|(a, b)| *a <= limit && limit <= *b);
                return (!inside).then_some(sign == "!=");
            }
            let mut ends = ranges.iter().flat_map(|(a, b)| [a, b]).map(|end| match sign {
                "<" => *end < limit,
                "<=" => *end <= limit,
                ">" => *end > limit,
                _ => *end >= limit,
            });
            let first = ends.next()?;
            ends.all(|r| r == first).then_some(first)
        };
        let whole = |(least, most): (i128, u128)| (Value::Integer(least), Value::from(most));
        let given = if width(from) > width(to) {
            vec![whole(to)]
        } else if from.0 < 0 && to.0 == 0 {
            let negative = Value::from(to.1 - from.0.unsigned_abs() + 1);
            vec![whole((0, from.1)), (negative, Value::from(to.1))]
        } else {
            vec![whole(from)]
        };
        if let Some(result) = result(&[whole(from)]).filter(|r| result(&given) == Some(*r)) {
            out.add(
                "clippy::invalid_upcast_comparisons",
                format!(
                    "because of the numeric bounds on `{}` prior to casting, this expression is always {result}",
                    src(value)
                ),
                o.span.clone(),
            );
        }
    }
}

/// The pinned `impossible_comparisons` and `redundant_comparisons`: `x < 1 && x > 2`, and `x < 1 && x < 2`.
pub(super) fn paired(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    if o.sign != "&&" {
        return;
    }
    // The compared expression, the operator with that expression on its left, and the constant.
    let part = |n| {
        let [a, sign, b] = binary(unwrapped(n)).filter(|[_, o, _]| matches!(src(*o), "<" | "<=" | ">" | ">="))?;
        let value = |n| body.typed.evaluated(n, None);
        match (value(a), value(b)) {
            (None, Some(value)) => Some((a, src(sign), value, body.typed.number(b))),
            (Some(value), None) => Some((b, turned(src(sign)), value, body.typed.number(a))),
            _ => None,
        }
    };
    let (Some((x, left, a, s)), Some((y, right, b, t))) = (part(o.left), part(o.right)) else {
        return;
    };
    let open = |t: Option<&str>| t.is_some_and(|t| t.starts_with('{'));
    let Some(order) = a.partial_cmp(&b).filter(|_| s == t || open(s) || open(t)) else {
        return;
    };
    if effects(x)
        || hidden(body, x)
        || !equal::code(x, y)
        || order.is_eq() && left.ends_with('=') && right.ends_with('=')
    {
        return;
    }
    let lesser = left.starts_with('<');
    let (rule, message, part) = if lesser == right.starts_with('<') {
        let first = match order {
            Ordering::Equal => left.ends_with('='),
            Ordering::Greater => lesser,
            Ordering::Less => !lesser,
        };
        let [a, b] = [o.left, o.right].map(|n| body.span(unwrapped(n)));
        if first {
            let message = "left-hand side of `&&` operator has no effect";
            ("clippy::redundant_comparisons", message, Some(a.start..b.start))
        } else {
            let sign = src(o.node)
                .get(a.end - o.node.range().start..)
                .and_then(|t| t.find("&&"));
            let message = "right-hand side of `&&` operator has no effect";
            ("clippy::redundant_comparisons", message, sign.map(|i| a.end + i..b.end))
        }
    } else if order.is_eq() || order.is_lt() == lesser {
        let message = "boolean expression will never evaluate to 'true'";
        ("clippy::impossible_comparisons", message, None)
    } else {
        return;
    };
    let hit = out.add(rule, message, o.span.clone());
    if let Some(part) = part {
        hit.also(part);
    }
}
