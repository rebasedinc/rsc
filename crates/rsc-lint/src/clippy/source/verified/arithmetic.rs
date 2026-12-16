use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for f in items(root).filter(|f| function(*f)) {
        for s in nodes(f, N::Statement) {
            if let Some((p, v)) = binding(s)
                && src(p) == "_"
                && child(s, N::Type).is_none()
            {
                if v.kind() == N::Literal && integer(v).is_some() {
                    out.add(
                        "clippy::default_numeric_fallback",
                        "default numeric fallback might occur",
                        v.range(),
                    )
                    .replace(REVIEW, format!("{}_i32", src(v)));
                }
                if v.kind() == N::Prefix
                    && let Some(r) =
                        nodes(v, N::Literal).find(|x| src(*x).contains('.') && src(*x).parse::<f64>().is_ok())
                {
                    out.add(
                        "clippy::default_numeric_fallback",
                        "default numeric fallback might occur",
                        r.range(),
                    )
                    .replace(REVIEW, format!("{}_f64", src(r)));
                }
            }
        }
        for n in f.descendants() {
            if let Some((c, b, other)) = branches(n) {
                if let Some((a, z)) = op(c, ">")
                    && let Some(v) = inner(b)
                    && let Some((x, y)) = op(v, "-")
                    && src(a) == src(y)
                    && src(z) == src(x)
                    && other.and_then(inner).and_then(integer) == Some(0)
                    && let Some(r) = token(c, ">")
                {
                    out.add(
                        "clippy::inverted_saturating_sub",
                        "inverted arithmetic check before subtraction",
                        r,
                    )
                    .also(v.range())
                    .edit(v.range(), REVIEW, format!("{} - {}", src(a), src(z)));
                }
                if let Some((a, z)) = op(c, "!=")
                    && integer(z) == Some(0)
                    && let Some(div) = nodes(b, N::Binary).find(|d| op(*d, "/").is_some_and(|(_, r)| src(r) == src(a)))
                {
                    out.add("clippy::manual_checked_ops", "manual checked division", c.range())
                        .also(div.range());
                }
            }
            if n.kind() == N::Statement
                && let Some((_, v)) = binding(n)
                && child(n, N::Type).is_some_and(|t| src(t) == "f32")
                && v.kind() == N::Literal
            {
                let value = src(v).replace('_', "");
                if let (Ok(a), Ok(b)) = (value.parse::<f32>(), value.parse::<f64>())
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
            if n.kind() == N::Path
                && let Some(t) = src(n).strip_prefix("std::")
                && t.ends_with("::MAX")
                && t.starts_with('u')
            {
                out.add(
                    "clippy::legacy_numeric_constants",
                    "usage of a legacy numeric constant",
                    n.range(),
                )
                .replace(MACHINE, t.to_owned());
            }
            if n.kind() == N::Prefix
                && src(n).starts_with('!')
                && let Some((a, _)) = arg(n).and_then(|x| op(x, "<"))
                && matches!(ty(f, src(a)), Some("f64" | "f32"))
            {
                out.add("clippy::neg_cmp_op_on_partial_ord", "the use of negated comparison operators on partially ordered types produces code that is hard to read and refactor, please consider using the `partial_cmp` method instead, to make it clear that the two values could be incomparable",n.range());
            }
            if n.kind() == N::Binary {
                arithmetic(f, n, out);
            }
            if let Some(get) = method(n, "leading_zeros")
                && let Some(x) = method(get, "get")
                && ty(f, src(x)).is_some_and(|t| t.starts_with("NonZero"))
            {
                out.add(
                    "clippy::needless_nonzero_get",
                    "unnecessary `get` before `leading_zeros`",
                    x.range().end + 1..get.range().end,
                )
                .edit(x.range().end..get.range().end, MACHINE, "");
            }
        }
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
        "<" if op(a, "+").is_some_and(|(x, _)| src(x) == src(b)) => {
            out.add(
                "clippy::panicking_overflow_checks",
                "you are trying to use classic C overflow conditions that will fail in Rust",
                n.range(),
            );
        }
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
