use super::*;
use rsc_analysis::Ty;

const LEGACY: &str = "clippy::legacy_numeric_constants";

pub(super) const ROWS: &[Row] = &[
    Row(&[LEGACY], Check::Node(&[Form::Path, Form::Call], legacy)),
    Row(
        &[LEGACY],
        Check::Node(&[Form::Use], |cx, n, out| {
            if cx.minor >= LEGACY_SINCE {
                imported(n, &mut |span, message, _| {
                    out.add(LEGACY, message, span);
                });
            }
        }),
    ),
    Row(
        &["clippy::default_numeric_fallback", "clippy::lossy_float_literal"],
        Check::Node(&[Form::Statement], literal),
    ),
    Row(&["clippy::manual_checked_ops"], Check::Body(&[Form::If], divided)),
    Row(
        &["clippy::neg_cmp_op_on_partial_ord"],
        Check::Node(&[Form::Prefix], |cx, n, out| {
            if src(n).starts_with('!')
                && let Some((a, _)) = arg(n).and_then(|x| op(x, "<"))
                && cx.inner.is_some_and(|f| matches!(ty(f, src(a)), Some("f64" | "f32")))
            {
                out.add(
                    "clippy::neg_cmp_op_on_partial_ord",
                    "the use of negated comparison operators on partially ordered types produces code that is hard to read and refactor, please consider using the `partial_cmp` method instead, to make it clear that the two values could be incomparable",
                    n.range(),
                );
            }
        }),
    ),
    Row(
        &[
            "clippy::checked_conversions",
            "clippy::imprecise_flops",
            "clippy::manual_ilog2",
            "clippy::mismatched_bit_width_type",
            "clippy::non_zero_suggestions",
            "clippy::suboptimal_flops",
        ],
        Check::Node(&[Form::Binary], |cx, n, out| {
            if let Some(f) = cx.inner {
                arithmetic(f, n, out);
            }
        }),
    ),
];

fn literal<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let Some((p, v)) = binding(s).filter(|_| cx.inner.is_some()) else {
        return;
    };
    let stated = child(s, N::Type);
    if src(p) == "_" && stated.is_none() {
        let number = match v.kind() {
            N::Literal if integer(v).is_some() => Some((v, "i32")),
            N::Prefix => nodes(v, N::Literal)
                .find(|x| src(*x).contains('.') && src(*x).parse::<f64>().is_ok())
                .map(|x| (x, "f64")),
            _ => None,
        };
        if let Some((n, suffix)) = number {
            out.add(
                "clippy::default_numeric_fallback",
                "default numeric fallback might occur",
                n.range(),
            )
            .replace(REVIEW, format!("{}_{suffix}", src(n)));
        }
    }
    let value = src(v).replace('_', "");
    if stated.is_some_and(|t| src(t) == "f32")
        && v.kind() == N::Literal
        && let (Ok(a), Ok(b)) = (value.parse::<f32>(), value.parse::<f64>())
        && f64::from(a) != b
    {
        let hit = out.add(
            "clippy::lossy_float_literal",
            "literal cannot be represented as the underlying type without loss of precision",
            v.range(),
        );
        // Show the exact stored integer. Rounding a second time can change a fractional value.
        if a.is_finite() && a.fract() == 0.0 && value.ends_with(".0") {
            hit.replace(MACHINE, crate::clippy::numeric::integral_float(a));
        }
    }
}

// The pinned `manual_checked_ops` needs an unsigned divisor without side effects. A signed `checked_div` also fails on
// `MIN / -1` (ndarray), and a call can differ between the test and the division (bytemuck).
fn divided<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((c, b, _)) = branches(n)
        && let Some((a, z)) = op(c, "!=")
        && integer(z) == Some(0)
        && place(a)
        && nodes(b, N::Binary).any(|d| op(d, "/").is_some_and(|(_, r)| src(r) == src(a)))
        && matches!(body.typed.ty(a), Some(Ty::Std(name, _)) if name.starts_with('u'))
    {
        out.add("clippy::manual_checked_ops", "manual checked division", c.range());
    }
}

fn arithmetic(f: Node<'_>, n: Node<'_>, out: &mut Output) {
    let Some([a, o, b]) = binary(n) else { return };
    match src(o) {
        "<=" if src(b) == "u8::MAX as u32" && ty(f, src(a)) == Some("u32") => out
            .add(
                "clippy::checked_conversions",
                "checked cast can be simplified",
                n.range(),
            )
            .replace(MACHINE, format!("u8::try_from({}).is_ok()", src(a))),
        "-" => {
            if let Some(v) = method(b, "leading_zeros") {
                let key = src(v);
                if let Some(k) = src(a).strip_suffix("::BITS")
                    && ty(f, key).is_some_and(|t| t != k)
                {
                    out.add(
                        "clippy::mismatched_bit_width_type",
                        "possible buggy implementation of `bit_width`",
                        n.range(),
                    )
                    .replace(REVIEW, format!("{key}.bit_width()"));
                } else if integer(a) == Some(31) && ty(f, key) == Some("u32") {
                    out.add("clippy::manual_ilog2", "manually reimplementing `ilog2`", n.range())
                        .replace(MACHINE, format!("{key}.ilog2()"));
                }
            } else if method(a, "exp").is_some() && src(b) == "1.0" {
                out.add(
                    "clippy::imprecise_flops",
                    "(e.pow(x) - 1) can be computed more accurately",
                    n.range(),
                );
            }
        }
        "+" => {
            if let Some((x, y)) = op(a, "*")
                && matches!(ty(f, src(x)), Some("f32" | "f64"))
            {
                out.add(
                    "clippy::suboptimal_flops",
                    "multiply and add expressions may be calculated more efficiently and accurately",
                    n.range(),
                )
                .replace(MACHINE, format!("{}.mul_add({}, {})", src(x), src(y), src(b)));
            }
        }
        "/" if method(a, "ln").is_some() && method(b, "ln").is_some() => {
            out.add(
                "clippy::suboptimal_flops",
                "log base can be expressed more clearly",
                n.range(),
            );
        }
        "/" | "%" => {
            if let Some(get) = direct_call(b, "u64::from")
                && let Some(x) = method(get, "get")
                && ty(f, src(x)) == Some("NonZeroU32")
            {
                out.add(
                    "clippy::non_zero_suggestions",
                    "consider using `NonZeroU64::from()` for more efficient and type-safe conversion",
                    b.range(),
                )
                .replace(REVIEW, format!("std::num::NonZeroU64::from({})", src(x)));
            }
        }
        _ => {}
    }
}

const INTEGERS: [&str; 12] = [
    "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize",
];

// A constant of a legacy module `std::<type>` that the primitive type now holds.
fn legacy_constant(t: &str, c: &str) -> bool {
    if INTEGERS.contains(&t) {
        return matches!(c, "MAX" | "MIN");
    }
    matches!(t, "f32" | "f64")
        && matches!(
            c,
            "DIGITS"
                | "EPSILON"
                | "INFINITY"
                | "MANTISSA_DIGITS"
                | "MAX"
                | "MAX_10_EXP"
                | "MAX_EXP"
                | "MIN"
                | "MIN_10_EXP"
                | "MIN_EXP"
                | "MIN_POSITIVE"
                | "NAN"
                | "NEG_INFINITY"
                | "RADIX"
        )
}

// The associated constants such as `u32::MAX` are stable since Rust 1.43.
const LEGACY_SINCE: u32 = 43;

// The pinned `legacy_numeric_constants`: a path to a constant of a legacy module, a call of `max_value` or
// `min_value` on an integer type, and an import of a legacy integer module or of a legacy constant. Imports through other
// paths need name resolution and stay silent.
fn legacy<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if cx.minor < LEGACY_SINCE {
        return;
    }
    if n.kind() == N::Postfix {
        if let Some((t, f)) = src(n).strip_suffix("()").and_then(|s| s.split_once("::"))
            && INTEGERS.contains(&t)
            && matches!(f, "max_value" | "min_value")
            && let Some(c) = f.get(..3)
        {
            out.add(LEGACY, "usage of a legacy numeric method", n.range())
                .replace(MACHINE, format!("{t}::{}", c.to_ascii_uppercase()));
        }
        return;
    }
    let mut parts = src(n).trim_start_matches("::").split("::").map(str::trim);
    let (first, t, c, more) = (parts.next(), parts.next(), parts.next(), parts.next());
    let constant = match (first, t, c, more) {
        (Some("std" | "core"), Some(t), Some(c), None) if legacy_constant(t, c) => Some((t, c)),
        // A name that a `use` item imports from a legacy module (num-rational).
        (Some(c), None, None, None)
            if c.bytes()
                .all(|b| b.is_ascii_uppercase() || b == b'_' || b == b'0' || b == b'1') =>
        {
            let mut found = None;
            for u in &cx.krate.files[cx.file].uses {
                imported(*u, &mut |_, _, name| {
                    found = found.or_else(|| name.filter(|(_, own)| *own == c));
                });
            }
            found
        }
        _ => None,
    };
    if let Some((t, c)) = constant.filter(|_| cx.item.is_none_or(|i| form(i) != Form::Use)) {
        // rustc gives a path in parentheses the span of the outermost parentheses, and the driver reports that span.
        out.add(LEGACY, "usage of a legacy numeric constant", cx.span(n))
            .replace(MACHINE, format!("{t}::{c}"));
    }
}

// Each import of a legacy module or of a legacy constant in a `use` item, with its message and the type and the name of
// the constant that it brings.
fn imported<'a>(n: Node<'a>, found: &mut dyn FnMut(Span, &'static str, Option<(&'a str, &'a str)>)) {
    const CONSTANT: &str = "importing a legacy numeric constant";
    const MODULE: &str = "importing legacy numeric constants";
    let Some(after) = token(n, "use") else { return };
    let words: Vec<_> = n
        .tokens()
        .filter(|(k, r)| {
            r.start >= after.end && !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_))
        })
        .map(|(_, r)| (slice(n, r.clone()), r))
        .filter(|(w, _)| *w != ":")
        .collect();
    let [("std" | "core", root), rest @ ..] = words.as_slice() else {
        return;
    };
    let leaf = |i: usize| {
        rest.get(i + 1)
            .is_none_or(|(w, _)| matches!(*w, "," | "}" | ";" | "as"))
    };
    match rest {
        // `use core::f64::{RADIX, MAX_EXP};` imports each legacy constant on its own (num-rational).
        [(t, _), ("{", _), list @ ..] if INTEGERS.contains(t) || matches!(*t, "f32" | "f64") => {
            for (i, (c, e)) in list.iter().enumerate() {
                let starts = rest.get(i + 1).is_some_and(|(p, _)| matches!(*p, "{" | ","));
                if legacy_constant(t, c) && leaf(i + 2) && starts {
                    found(e.clone(), CONSTANT, Some((*t, *c)));
                }
            }
        }
        // `use std::u32;`, `use std::u32::*;` and `use std::u32::MAX;`.
        [(t, r), tail @ ..] if INTEGERS.contains(t) || matches!(*t, "f32" | "f64") => {
            let (c, e) = tail.first().map_or((";", r), |(c, e)| (*c, e));
            if legacy_constant(t, c) && leaf(1) {
                found(root.start..e.end, CONSTANT, Some((*t, c)));
            } else if INTEGERS.contains(t) && matches!(c, ";" | "*" | "as") {
                found(root.start..r.end, MODULE, None);
            }
        }
        // `use std::{u32, ..};` names each legacy module at depth one.
        [("{", _), inner @ ..] => {
            let mut depth = 0usize;
            for (i, (w, r)) in inner.iter().enumerate() {
                match *w {
                    "{" => depth += 1,
                    "}" => depth = depth.saturating_sub(1),
                    t if depth == 0
                        && INTEGERS.contains(&t)
                        && inner.get(i.wrapping_sub(1)).is_none_or(|(p, _)| *p == ",")
                        && leaf(i + 1) =>
                    {
                        found(r.clone(), MODULE, None);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}
