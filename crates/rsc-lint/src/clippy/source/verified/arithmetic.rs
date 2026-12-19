use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, minor: u32) {
    // The associated constants such as `u32::MAX` are stable since Rust 1.43.
    let legacy_on = minor >= 43;
    // A function reports in its own loop below, in the order of the source.
    let mut bodies = functions(root).map(|f| f.range()).peekable();
    let mut uses = 0..0;
    // The legacy constants that a `use` item of the file imports by name, with their type.
    let mut imported = Vec::new();
    for n in root.descendants() {
        let at = n.range().start;
        while bodies.peek().is_some_and(|b| b.end <= at) {
            bodies.next();
        }
        if legacy_on && bodies.peek().is_none_or(|b| at < b.start) {
            legacy(n, &mut uses, &mut imported, out);
        }
    }
    for f in functions(root) {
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
        let mut uses = 0..0;
        let mut local = imported.clone();
        for n in f.descendants() {
            if legacy_on {
                legacy(n, &mut uses, &mut local, out);
            }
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
                // The pinned rule needs an unsigned divisor without side effects. A signed `checked_div` also fails
                // on `MIN / -1` (ndarray), and a call can differ between the test and the division (bytemuck).
                if let Some((a, z)) = op(c, "!=")
                    && integer(z) == Some(0)
                    && place(a)
                    && let Some(div) = nodes(b, N::Binary).find(|d| op(*d, "/").is_some_and(|(_, r)| src(r) == src(a)))
                    && matches!(
                        rsc_analysis::Declared::of(root, f).ty(a),
                        Some(rsc_analysis::Type::Stated(
                            "u8" | "u16" | "u32" | "u64" | "u128" | "usize"
                        ))
                    )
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

// The pinned `legacy_numeric_constants`: a path to a constant of a legacy module, a call of `max_value` or
// `min_value` on an integer type, and an import of a legacy integer module or of a legacy constant. Imports through other paths need
// name resolution and stay silent.
fn legacy<'a>(n: Node<'a>, uses: &mut Span, imported: &mut Vec<(&'a str, &'a str)>, out: &mut Output) {
    const RULE: &str = "clippy::legacy_numeric_constants";
    match n.kind() {
        // rustc gives a path in parentheses the span of the outermost parentheses, and the driver reports that span.
        N::Path | N::Aggregate if !uses.contains(&n.range().start) => {
            let mut p = n;
            while p.kind() == N::Aggregate && src(p).starts_with('(') && !src(p).ends_with(",)") {
                let Some(c) = one(p) else { return };
                p = c;
            }
            let mut parts = src(p).trim_start_matches("::").split("::").map(str::trim);
            if p.kind() == N::Path
                && let (Some("std" | "core"), Some(t), Some(c), None) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                && legacy_constant(t, c)
            {
                out.add(RULE, "usage of a legacy numeric constant", n.range())
                    .replace(MACHINE, format!("{t}::{c}"));
                *uses = n.range();
            } else if p.kind() == N::Path
                && let Some((c, t)) = imported.iter().find(|(c, _)| *c == src(p))
            {
                // A name that a `use` item imports from a legacy module (num-rational).
                out.add(RULE, "usage of a legacy numeric constant", n.range())
                    .replace(MACHINE, format!("{t}::{c}"));
                *uses = n.range();
            }
        }
        // The arguments of a standard macro are code: a legacy path or an imported name there counts too
        // (aho-corasick: `assert!(n <= core::u16::MAX as usize)`, num-rational: `assert_eq!(RADIX, 2)`).
        N::Expression
            if called(n).is_some_and(|m| {
                matches!(
                    m,
                    "assert"
                        | "assert_eq"
                        | "assert_ne"
                        | "debug_assert"
                        | "debug_assert_eq"
                        | "debug_assert_ne"
                        | "format"
                        | "print"
                        | "println"
                        | "eprint"
                        | "eprintln"
                        | "write"
                        | "writeln"
                        | "panic"
                )
            }) =>
        {
            let Some(tree) = child(n, N::TokenTree) else { return };
            let toks: Vec<(&str, Span)> = tree
                .tokens()
                .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
                .map(|(_, r)| (slice(tree, r.clone()), r))
                .collect();
            let word = |k: usize| toks.get(k).map(|(w, _)| *w);
            for (k, (w, r)) in toks.iter().enumerate() {
                let before = k.checked_sub(1).and_then(word);
                let qualified = if matches!(*w, "std" | "core")
                    && [1, 2, 4, 5].iter().all(|d| word(k + d) == Some(":"))
                    && let (Some(t), Some(c)) = (word(k + 3), word(k + 6))
                    && legacy_constant(t, c)
                    && !matches!(word(k + 7), Some(":" | "("))
                {
                    let start = if before == Some(":") { k.saturating_sub(2) } else { k };
                    toks.get(start)
                        .zip(toks.get(k + 6))
                        .map(|(a, b)| (a.1.start..b.1.end, t, c))
                } else {
                    None
                };
                let bare = imported
                    .iter()
                    .find(|(c, _)| c == w)
                    .filter(|_| !matches!(before, Some(":" | ".")) && !matches!(word(k + 1), Some(":" | "(")))
                    .map(|(c, t)| (r.clone(), *t, *c));
                if let Some((span, t, c)) = qualified.or(bare) {
                    out.add(RULE, "usage of a legacy numeric constant", span)
                        .replace(MACHINE, format!("{t}::{c}"));
                }
            }
        }
        N::Postfix => {
            if let Some((t, f)) = src(n).strip_suffix("()").and_then(|s| s.split_once("::"))
                && INTEGERS.contains(&t)
                && matches!(f, "max_value" | "min_value")
                && let Some(c) = f.get(..3)
            {
                out.add(RULE, "usage of a legacy numeric method", n.range())
                    .replace(MACHINE, format!("{t}::{}", c.to_ascii_uppercase()));
            }
        }
        N::Item if word(n, "use") => {
            *uses = n.range();
            let Some(after) = token(n, "use") else { return };
            let words: Vec<_> = n
                .tokens()
                .filter(|(k, r)| {
                    r.start >= after.end
                        && !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_))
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
                // `use std::u32;`, `use std::u32::*;` and `use std::u32::MAX;`.
                [(t, r), tail @ ..] if INTEGERS.contains(t) || matches!(*t, "f32" | "f64") => {
                    // `use core::f64::{RADIX, MAX_EXP};` imports each legacy constant on its own (num-rational).
                    if tail.first().is_some_and(|(w, _)| *w == "{") {
                        for (i, (c, e)) in tail.iter().enumerate().skip(1) {
                            if legacy_constant(t, c)
                                && leaf(i + 1)
                                && tail.get(i - 1).is_some_and(|(p, _)| matches!(*p, "{" | ","))
                            {
                                out.add(RULE, "importing a legacy numeric constant", e.clone());
                                imported.push((*c, *t));
                            }
                        }
                        return;
                    }
                    let (c, e) = tail.first().map_or((";", r), |(c, e)| (*c, e));
                    if legacy_constant(t, c) && leaf(1) {
                        imported.push((c, *t));
                    }
                    let (end, message) = if legacy_constant(t, c) && leaf(1) {
                        (e.end, "importing a legacy numeric constant")
                    } else if INTEGERS.contains(t) && matches!(c, ";" | "*" | "as") {
                        (r.end, "importing legacy numeric constants")
                    } else {
                        return;
                    };
                    out.add(RULE, message, root.start..end);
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
                                out.add(RULE, "importing legacy numeric constants", r.clone());
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}
