use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for item in items(root) {
        for n in item.descendants() {
            match n.kind() {
                N::Literal => literal(n, out),
                N::Expression => conditional(n, out),
                N::Postfix => {
                    if let Some(bound) = method(n, "min")
                        && let Some(v) = method(bound, "max")
                        && let (Some(lo), Some(hi)) = (arg(bound).and_then(integer), arg(n).and_then(integer))
                    {
                        if lo >= hi {
                            out.add(
                                "clippy::min_max",
                                "this `min`/`max` combination leads to constant result",
                                n.range(),
                            );
                        } else {
                            out.add(
                                "clippy::manual_clamp",
                                "clamp-like pattern without using clamp function",
                                n.range(),
                            )
                            .replace(REVIEW, format!("{}.clamp({lo}, {hi})", src(v)));
                        }
                    }
                }
                N::Binary => arithmetic(item, n, out),
                _ => {}
            }
        }
    }
}

fn literal(n: Node<'_>, out: &mut Output) {
    let s = src(n);
    if let Some(value) = s.strip_suffix("f64")
        && value.len() >= 5
        && std::f64::consts::PI.to_string().starts_with(value)
    {
        out.add(
            "clippy::approx_constant",
            "approximate value of `f64::consts::PI` found",
            n.range(),
        );
    }
    if let Some(value) = s.strip_suffix("f32")
        && let Ok(f) = value.parse::<f32>()
        && let Some((whole, decimal)) = f.to_string().split_once('.')
        && value.len() > whole.len() + decimal.len() + 1
        && decimal.len() > 3
    {
        let mut digits = String::new();
        for (i, c) in decimal.chars().enumerate() {
            if i > 0 && i % 3 == 0 {
                digits.push('_');
            }
            digits.push(c);
        }
        out.add(
            "clippy::excessive_precision",
            "float has excessive precision",
            n.range(),
        )
        .replace(MACHINE, format!("{whole}.{digits}_f32"));
    }
}

fn conditional(n: Node<'_>, out: &mut Output) {
    let Some((test, yes, no)) = branches(n) else { return };
    let Some([x, cmp, y]) = binary(test) else { return };
    let Some([dest, action, rhs]) = inner(yes).and_then(binary) else {
        return;
    };
    if dest.text() != x.text() {
        return;
    }
    let (a, b) = (src(x), src(y));
    match (src(cmp), src(action), src(rhs), no.and_then(inner)) {
        (">", "-", r, Some(other)) if b == r => {
            if let Some((l, r)) = op(other, "-")
                && src(l) == b
                && src(r) == a
            {
                out.add(
                    "clippy::manual_abs_diff",
                    "manual absolute difference pattern without using `abs_diff`",
                    n.range(),
                )
                .replace(MACHINE, format!("{a}.abs_diff({b})"));
            } else if src(other) == "0" {
                out.add(
                    "clippy::implicit_saturating_sub",
                    "manual arithmetic check found",
                    n.range(),
                )
                .replace(MACHINE, format!("{a}.saturating_sub({b})"));
            }
        }
        ("<", "+=", "1", None) if b.ends_with("::MAX") => {
            out.add(
                "clippy::implicit_saturating_add",
                "manual saturating add detected",
                n.range(),
            )
            .replace(MACHINE, format!("{a} = {a}.saturating_add(1);"));
        }
        (">", "-=", "1", None) if b == "0" => {
            out.add(
                "clippy::implicit_saturating_sub",
                "implicitly performing saturating subtraction",
                n.range(),
            )
            .replace(MACHINE, format!("{a} = {a}.saturating_sub(1);"));
        }
        _ => {}
    }
}

fn arithmetic(item: Node<'_>, n: Node<'_>, out: &mut Output) {
    let Some([a, s, b]) = binary(n) else { return };
    let (x, y) = (src(a), src(b));
    match src(s) {
        "-" if x.ends_with("::BITS") => {
            if let Some(v) = method(b, "leading_zeros")
                && ty(item, src(v)) == x.strip_suffix("::BITS")
            {
                out.add(
                    "clippy::manual_bit_width",
                    "manual implementation of `bit_width`",
                    n.range(),
                )
                .replace(MACHINE, format!("{}.bit_width()", src(v)));
            }
        }
        "*" if y == "8" => {
            if let Some(t) = x.strip_prefix("size_of::<").and_then(|v| v.strip_suffix(">()"))
                && matches!(
                    t,
                    "u8" | "u16" | "u32" | "u64" | "u128" | "usize" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize"
                )
            {
                out.add(
                    "clippy::manual_bits",
                    "usage of `size_of::<T>()` to obtain the size of `T` in bits",
                    n.range(),
                )
                .replace(MACHINE, format!("{t}::BITS as usize"));
            }
        }
        "==" if y == "1" => {
            if let Some(v) = method(a, "count_ones") {
                out.add(
                    "clippy::manual_is_power_of_two",
                    "manually reimplementing `is_power_of_two`",
                    n.range(),
                )
                .replace(MACHINE, format!("{}.is_power_of_two()", src(v)));
            }
        }
        "|" => {
            if let (Some((v, l)), Some((w, r))) = (op(a, "<<"), op(b, ">>"))
                && v.text() == w.text()
                && let (Some(left), Some(right)) = (integer(l), integer(r))
                && let Some(width) = ty(item, src(v))
                    .and_then(|t| t.strip_prefix('u'))
                    .and_then(|t| t.parse::<u64>().ok())
                && left > 0
                && right > 0
                && left.checked_add(right) == Some(width)
            {
                out.add(
                    "clippy::manual_rotate",
                    "there is no need to manually implement bit rotation",
                    n.range(),
                )
                .replace(MACHINE, format!("{}.rotate_left({left})", src(v)));
            }
        }
        "%" => {
            if let Some((m, c)) = op(a, "+")
                && let Some((v, d)) = op(m, "%")
                && b.text() == c.text()
                && b.text() == d.text()
                && integer(b).is_some_and(|i| i > 0)
            {
                out.add(
                    "clippy::manual_rem_euclid",
                    "manual `rem_euclid` implementation",
                    n.range(),
                )
                .replace(MACHINE, format!("{}.rem_euclid({y})", src(v)));
            }
        }
        "&&" | "||" => bounds(n, a, b, out),
        "/" if matches!(x, "0.0" | "0.0f32" | "0.0f64") && y == "0.0" => {
            out.add(
                "clippy::zero_divided_by_zero",
                "constant division of `0.0` with `0.0` will always result in NaN",
                n.range(),
            );
        }
        "*" if y == "-1" && a.kind() == N::Path => out
            .add(
                "clippy::neg_multiply",
                "this multiplication by -1 can be written more succinctly",
                n.range(),
            )
            .replace(MACHINE, format!("-{x}")),
        "^" if integer(a).is_some() && integer(b).is_some() => {
            out.add(
                "clippy::suspicious_xor_used_as_pow",
                "`^` is not the exponentiation operator",
                n.range(),
            );
        }
        _ => {}
    }
}

fn bounds(n: Node<'_>, a: Node<'_>, b: Node<'_>, out: &mut Output) {
    let (Some([v, l, lo]), Some([w, r, hi])) = (binary(a), binary(b)) else {
        return;
    };
    if v.text() != w.text() {
        return;
    }
    let x = src(v);
    match (src(l), src(r), word(n, "||") || op(n, "||").is_some()) {
        (">=", "<", false) if integer(lo).zip(integer(hi)).is_some_and(|(a, b)| a < b) => {
            out.add(
                "clippy::manual_range_contains",
                "manual `Range::contains` implementation",
                n.range(),
            )
            .replace(MACHINE, format!("({}..{}).contains(&{x})", src(lo), src(hi)));
        }
        (left, right, or)
            if left == right
                && src(lo)
                    .strip_suffix("::INFINITY")
                    .is_some_and(|t| src(hi) == format!("{t}::NEG_INFINITY")) =>
        {
            if or && left == "==" {
                out.add(
                    "clippy::manual_is_infinite",
                    "manually checking if a float is infinite",
                    n.range(),
                )
                .replace(MACHINE, format!("{x}.is_infinite()"));
            }
            if !or && left == "!=" {
                // Both inequalities hold for NaN. An is_finite call alone would return false.
                let hit = out.add(
                    "clippy::manual_is_finite",
                    "manually checking if a float is finite",
                    n.range(),
                );
                if identifier(v) && matches!(src(lo), "f32::INFINITY" | "f64::INFINITY") {
                    hit.replace(REVIEW, format!("!{x}.is_infinite()"));
                }
            }
        }
        _ => {}
    }
}
