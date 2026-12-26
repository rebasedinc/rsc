//! The pinned casts between numbers: the values that the new type cannot hold, and the casts that `From` can write.

use super::*;
use rsc_analysis::Ty;

pub(super) const ROWS: &[Row] = &[Row(
    "cast_abs_to_unsigned cast_lossless cast_possible_truncation cast_possible_wrap cast_precision_loss cast_sign_loss",
    Check::Body(&[Form::Binary], cast),
)];

/// The most operations that decide the bits of one value.
const STEPS: u32 = 64;

/// A type of numbers, or `bool` with 1 bit.
struct Number {
    name: &'static str,
    /// The target gives the size of `isize` and `usize`.
    bits: u32,
    signed: bool,
    float: bool,
    pointer: bool,
}

impl Number {
    fn of(body: &Body<'_>, n: Node<'_>) -> Option<Self> {
        let ty = body.typed.ty(n)?;
        let Ty::Std(name, _) = ty else { return None };
        let bits = match name {
            "bool" => 1,
            "f32" => 32,
            "f64" => 64,
            _ => {
                let (least, greatest) = body.typed.limits(&ty)?;
                u128::BITS - greatest.leading_zeros() + u32::from(least < 0)
            }
        };
        Some(Self {
            name,
            bits,
            signed: name.starts_with('i'),
            float: name.starts_with('f'),
            pointer: name.ends_with("size"),
        })
    }
}

fn cast<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some([value, _, target]) = binary(n).filter(|[_, o, _]| src(*o) == "as") else {
        return;
    };
    let (Some(from), Some(to)) = (Number::of(body, value), Number::of(body, n)) else {
        return;
    };
    let gated = child(target, N::Path).is_some_and(|p| body.gated(p) != Some(false));
    if to.name == "bool" || gated || exact(value, src(target)) {
        return;
    }
    let (span, truth) = (body.span(n), from.name == "bool");
    let casting = format!("casting `{}` to `{}`", from.name, to.name);
    let shown = || match unwrapped(value) {
        inner if src(inner).starts_with('-') => text::written(inner),
        _ => text::written(value),
    };
    // The types differ only in the sign.
    let twins = !from.float && from.name.get(1..) == to.name.get(1..);
    let resign = |found: &mut Report| {
        if twins && body.minor >= 87 {
            let sign = if to.signed { "signed" } else { "unsigned" };
            found.replace(REVIEW, format!("{}.cast_{sign}()", text::receiver(value)));
        }
    };

    let bits = || {
        let mut steps = STEPS;
        let bits = width(body, &from, value, &mut steps);
        // Without the fact that decides, no bits give no finding.
        if steps == 0 { 0 } else { bits }
    };
    let truncated = match (from.pointer, to.pointer) {
        _ if from.float => (!to.float || from.bits > to.bits).then_some(""),
        _ if truth || to.float => None,
        (true, false) if to.bits == 32 => Some(" on targets with 64-bit wide pointers"),
        (true, false) => (to.bits < 32).then_some(""),
        (false, true) => (bits() == 64).then_some(" on targets with 32-bit wide pointers"),
        _ => (to.bits < bits()).then_some(""),
    };
    if let Some(suffix) = truncated {
        let message = format!("{casting} may truncate the value{suffix}");
        let found = out.add("clippy::cast_possible_truncation", message, span.clone());
        if !from.float && body.constant(n).is_none() && !body.compiled(n) {
            let edit = match src(target) {
                "_" => format!("{}.try_into()", text::receiver(value)),
                ty => format!("{ty}::try_from({})", shown()),
            };
            found.replace(UNSPECIFIED, edit);
        }
    }

    if to.signed && !from.signed && !from.float && !truth {
        let suffix = match (from.pointer, to.pointer) {
            (true, false) if to.bits >= 16 => Some(to.bits),
            (false, true) if from.bits >= 16 => Some(from.bits),
            _ => None,
        };
        let suffix = suffix.filter(|bits| *bits <= 64);
        if suffix.is_some() || from.pointer == to.pointer && from.bits == to.bits {
            let suffix = suffix.map_or(String::new(), |bits| {
                format!(" on targets with {bits}-bit wide pointers")
            });
            let message = format!("{casting} may wrap around the value{suffix}");
            resign(out.add("clippy::cast_possible_wrap", message, span.clone()));
        }
    }

    let unsigned = !to.signed && !to.float;
    if unsigned && (from.float || from.signed && !positive(body, value) && !hidden(body, value)) {
        let message = format!("{casting} may lose the sign of the value");
        resign(out.add("clippy::cast_sign_loss", message, span.clone()));
    }

    if to.float && !from.float && (from.pointer || from.bits >= to.bits) {
        let bits = if from.pointer {
            "can be up to 64 bits wide depending on the target architecture".to_owned()
        } else {
            format!("is {} bits wide", from.bits)
        };
        let mantissa = if to.bits == 64 { 52 } else { 23 };
        let message = format!(
            "{casting} may cause a loss of precision (`{}` {bits}, but `{}`'s mantissa is only {mantissa} bits wide)",
            from.name, to.name
        );
        out.add("clippy::cast_precision_loss", message, span.clone());
    }

    let call = unwrapped(value);
    if from.signed
        && unsigned
        && let Some(own) = method(call, "abs").filter(|_| arg(call).is_none())
    {
        // Another size keeps the cast.
        let span = if twins { span.clone() } else { value.range() };
        let message = format!("casting the result of `{}::abs()` to {}", from.name, to.name);
        out.add("clippy::cast_abs_to_unsigned", message, span)
            .replace(MACHINE, format!("{}.unsigned_abs()", text::receiver(own)));
    }

    let wider = !from.pointer && !to.pointer && from.bits < to.bits;
    let lossless = if truth {
        body.minor >= 28
    } else if from.float {
        wider && to.float
    } else {
        wider && !(from.signed && unsigned)
    };
    if lossless {
        let edit = match (src(target), shown()) {
            ("_", _) => format!("{}.into()", text::receiver(value)),
            (ty, value) if ty.contains('<') => format!("<{ty}>::from({value})"),
            (ty, value) => format!("{ty}::from({value})"),
        };
        let message = format!(
            "casts from `{}` to `{}` can be expressed infallibly using `From`",
            from.name, to.name
        );
        out.add("clippy::cast_lossless", message, span).replace(MACHINE, edit);
    }
}

/// Whether a value is a decimal integer that the float holds exactly. `unnecessary_cast` owns this cast.
fn exact(value: Node<'_>, float: &str) -> bool {
    let mantissa = match float {
        "f32" => 23,
        "f64" => 52,
        _ => return false,
    };
    let decimal = !["0x", "0o", "0b"].iter().any(|radix| src(value).contains(radix));
    let number = numbers::value(value).filter(|v| decimal && *v != 0);
    number.is_some_and(|v| u128::BITS - v.unsigned_abs().leading_zeros() <= mantissa)
}

/// Whether a macro call or a constant that only the compiler reads decides a part of a value.
fn hidden<'a>(body: &Body<'a>, n: Node<'a>) -> bool {
    nodes(n, N::Expression).any(|m| called(m).is_some()) || body.typed.opaque(n)
}

/// The most bits that a value can have, as the pinned rule reads its operations. No step is left when the values of
/// locals repeat too many operations, or when the fact that decides is hidden.
fn width<'a>(body: &Body<'a>, from: &Number, n: Node<'a>, steps: &mut u32) -> u32 {
    let n = body.initial(n);
    *steps = if called(n).is_some() {
        0
    } else {
        steps.saturating_sub(1)
    };
    if *steps == 0 {
        return 0;
    }
    let mut number = |n| {
        let value = body.typed.value(n);
        if value.is_none() && hidden(body, n) {
            *steps = 0;
        }
        value
    };
    let mut constant = |n| number(n).map(|v| u128::BITS - v.leading_zeros());
    let block = if word(n, "unsafe") {
        child(n, N::Block)
    } else {
        Some(n).filter(|n| n.kind() == N::Block)
    };
    if let Some(block) = block {
        return result(block).map_or(from.bits, |v| width(body, from, v, steps));
    }
    if let (Some(name), Some(own)) = (method_name(n), n.method_receiver()) {
        let args: Vec<_> = n.child_nodes().skip(1).collect();
        return match (name, &args[..]) {
            ("signum", []) => 0,
            (_, [limit]) if !from.signed => {
                let most = if name == "min" { constant(*limit) } else { None };
                width(body, from, own, steps).min(most.unwrap_or(u32::MAX))
            }
            ("clamp", [least, most]) => match (constant(*least), constant(*most)) {
                (Some(least), Some(most)) => least.max(most),
                _ => from.bits,
            },
            _ => from.bits,
        };
    }
    let Some([a, o, b]) = binary(n) else { return from.bits };
    match src(o) {
        "as" => width(body, from, a, steps),
        "/" if from.signed => width(body, from, a, steps),
        "/" => {
            let less = constant(b).map_or(0, |b| b.saturating_sub(1));
            width(body, from, a, steps).saturating_sub(less)
        }
        "%" => {
            let most = constant(b).unwrap_or(u32::MAX);
            width(body, from, a, steps).min(most)
        }
        "&" => {
            let most = [constant(a), constant(b)]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(u32::MAX);
            let sides = width(body, from, a, steps).min(width(body, from, b, steps));
            sides.min(most)
        }
        ">>" => {
            let shift = number(b).and_then(|s| u32::try_from(s).ok());
            width(body, from, a, steps).saturating_sub(shift.unwrap_or(0))
        }
        _ => from.bits,
    }
}

/// Whether the pinned rule knows that a signed value is not negative. It ignores an overflow.
fn positive<'a>(body: &Body<'a>, n: Node<'a>) -> bool {
    let signs = |operators: &[&str]| {
        let mut parts = Vec::new();
        operands(n, operators, &mut parts);
        parts.into_iter().map(|p| sign(body, p)).collect::<Option<Vec<_>>>()
    };
    sign(body, n) == Some(true)
        || signs(&["*", "/"]).is_some_and(|all| all.iter().filter(|s| !**s).count() % 2 == 0)
        || signs(&["+"]).is_some_and(|all| all.iter().all(|s| *s))
}

/// The operands of a chain of operators. The left side of `%` and `>>` decides the sign of a product.
fn operands<'a>(n: Node<'a>, operators: &[&str], out: &mut Vec<Node<'a>>) {
    match binary(unwrapped(n)) {
        Some([a, o, b]) if operators.contains(&src(o)) => {
            operands(a, operators, out);
            operands(b, operators, out);
        }
        Some([a, o, _]) if matches!(src(o), "%" | ">>") && operators.contains(&"*") => out.push(a),
        _ => out.push(n),
    }
}

/// `true` for zero or a positive value, `false` for a negative value.
fn sign<'a>(body: &Body<'a>, n: Node<'a>) -> Option<bool> {
    if let Some(value) = body.typed.integer(n) {
        return Some(value >= 0);
    }
    let call = unwrapped(n);
    if src(call).ends_with("::max_value()") {
        return Some(true);
    }
    let (mut name, own) = (method_name(call)?, call.method_receiver()?);
    let mut at = own;
    // Each step enters a receiver, so the depth of the tree bounds the loop.
    while matches!(name, "unwrap" | "unwrap_unchecked" | "expect" | "into_ok")
        && let Some((below, next)) = method_name(unwrapped(at)).zip(unwrapped(at).method_receiver())
    {
        (name, at) = (below, next);
    }
    match name {
        "pow" | "saturating_pow" | "checked_pow" if let Some(exponent) = arg(call) => {
            let (base, even) = (sign(body, own), body.typed.value(exponent).map(|v| v % 2 == 0));
            match (base, even) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            }
        }
        "checked_abs"
        | "saturating_abs"
        | "isqrt"
        | "checked_isqrt"
        | "rem_euclid"
        | "checked_rem_euclid"
        | "wrapping_rem_euclid" => Some(true),
        _ => None,
    }
}
