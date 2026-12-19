use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for item in items(root) {
        // Preorder visits a const context and a parenthesized group before the nodes in them.
        let mut consts = Vec::new();
        let mut group: Option<(Span, Span)> = None;
        for n in item.descendants() {
            if n.kind() == N::Aggregate
                && src(n).starts_with('(')
                && let Some(content) = one(n)
            {
                let here = n.range();
                let outer = group
                    .filter(|(_, inner)| *inner == here)
                    .map_or(here, |(outer, _)| outer);
                group = Some((outer, content.range()));
            }
            if const_context(n) {
                consts.push(n.range());
            }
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
                N::Binary => {
                    arithmetic(item, n, out);
                    let here = n.range();
                    let span = group
                        .clone()
                        .filter(|(_, inner)| *inner == here)
                        .map_or(here, |(outer, _)| outer);
                    literal_cast(n, span.clone(), out);
                    // `contains` is not a const function.
                    if !consts.iter().any(|r| r.contains(&n.range().start))
                        && let Some([a, o, b]) = binary(n)
                        && matches!(src(o), "&&" | "||" | "&" | "|")
                    {
                        contains(span, a, src(o), b, out);
                    }
                }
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
            } else if src(other) == "0" && place(x) && place(y) {
                // The pinned rule skips an operand that can have a side effect, such as a call.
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
        // The pinned rule needs a local as the target and no `else`.
        (">", "-=", "1", None) if b == "0" && no.is_none() && identifier(x) => {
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

// The pinned `manual_range_contains`: one local compared with two constants in opposite directions.
// `&&` needs an inclusive lower bound and gives `(lo..hi).contains(&x)`. `||` needs an exclusive one and gives
// the negation, except for floats, where NaN changes the result. A chain of the same operator checks its last pair.
fn contains(span: Span, a: Node<'_>, o: &str, b: Node<'_>, out: &mut Output) {
    if let (Some((x, p, less_p, inc_p)), Some((y, q, less_q, inc_q))) = (comparison(a), comparison(b))
        && src(x) == src(y)
        && less_p != less_q
    {
        let and = matches!(o, "&&" | "&");
        // With `&&` the lower bound is the one that the local exceeds.
        let ((lo, lo_inc), (hi, hi_inc)) = if and == less_q {
            ((p, inc_p), (q, inc_q))
        } else {
            ((q, inc_q), (p, inc_p))
        };
        if let (Some((lv, lf)), Some((hv, hf))) = (constant(lo), constant(hi))
            && lv < hv
            && lo_inc == and
            && (and || !lf && !hf)
        {
            let (kind, range) = if hi_inc == and {
                ("RangeInclusive", "..=")
            } else {
                ("Range", "..")
            };
            let (not, space) = (
                if and { "" } else { "!" },
                if src(lo).ends_with('.') { " " } else { "" },
            );
            out.add(
                "clippy::manual_range_contains",
                format!("manual `{not}{kind}::contains` implementation"),
                span,
            )
            .replace(
                MACHINE,
                format!("{not}({}{space}{range}{}).contains(&{})", src(lo), src(hi), src(x)),
            );
        }
    }
    if let Some([_, o2, rest]) = binary(bare(a))
        && src(o2) == o
        && balanced(slice(a, rest.range().start..b.range().end))
    {
        contains(rest.range().start..b.range().end, rest, o, b, out);
    }
}

fn balanced(text: &str) -> bool {
    text.matches('(').count() == text.matches(')').count()
}

// A comparison of a local binding with a constant: the local, the constant, whether the local is the smaller side
// and whether the comparison is inclusive.
fn comparison(n: Node<'_>) -> Option<(Node<'_>, Node<'_>, bool, bool)> {
    let [l, o, r] = binary(bare(n))?;
    let (less, inc) = match src(o) {
        "<" => (true, false),
        "<=" => (true, true),
        ">" => (false, false),
        ">=" => (false, true),
        _ => return None,
    };
    let local = |v: Node<'_>| identifier(v) && src(v).starts_with(|c: char| c.is_lowercase() || c == '_');
    if local(l) {
        constant(r).map(|_| (l, r, less, inc))
    } else {
        (local(r) && constant(l).is_some()).then_some((r, l, !less, inc))
    }
}

// The value of a numeric, character or byte literal, with or without a minus sign, and whether it is a float.
fn constant(n: Node<'_>) -> Option<(f64, bool)> {
    if n.kind() == N::Prefix && src(n).starts_with('-') {
        return arg(n).and_then(constant).map(|(v, f)| (-v, f));
    }
    if n.kind() != N::Literal {
        return None;
    }
    let s = src(n).replace('_', "");
    if let Some(c) = s
        .strip_prefix("b'")
        .or_else(|| s.strip_prefix('\''))
        .and_then(|c| c.strip_suffix('\''))
    {
        let mut chars = c.chars();
        let v = match (chars.next()?, chars.as_str()) {
            (c, "") => u32::from(c),
            ('\\', "n") => 10,
            ('\\', "r") => 13,
            ('\\', "t") => 9,
            ('\\', "0") => 0,
            ('\\', e @ ("\\" | "'" | "\"")) => u32::from(e.chars().next()?),
            ('\\', e) => u32::from_str_radix(
                e.strip_prefix('x')
                    .or_else(|| e.strip_prefix("u{")?.strip_suffix('}'))?,
                16,
            )
            .ok()?,
            _ => return None,
        };
        return Some((f64::from(v), false));
    }
    let (digits, radix) = match s.get(..2) {
        Some("0x") => (s.get(2..)?, 16),
        Some("0o") => (s.get(2..)?, 8),
        Some("0b") => (s.get(2..)?, 2),
        _ => (s.as_str(), 10),
    };
    let int = [
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
    ]
    .iter()
    .find_map(|t| digits.strip_suffix(t))
    .unwrap_or(digits);
    if let Ok(v) = u128::from_str_radix(int, radix) {
        // Only the order of the two bounds matters.
        return Some((v as f64, false));
    }
    if radix != 10 {
        return None;
    }
    let float = digits
        .strip_suffix("f32")
        .or_else(|| digits.strip_suffix("f64"))
        .unwrap_or(digits);
    float.parse().ok().map(|v| (v, true))
}

// The pinned `unnecessary_cast` for a literal, which needs no type: an unsuffixed integer or float literal cast to a
// primitive of its kind, a decimal integer that the float holds exactly, and an integer suffixed with the target.
// A negative integer cast to a float and a suffixed float stay silent: the pinned edit drops the sign or fraction.
fn literal_cast(n: Node<'_>, span: Span, out: &mut Output) {
    let Some([v, o, t]) = binary(n) else { return };
    let to = src(t);
    let float_to = matches!(to, "f32" | "f64");
    if src(o) != "as" || !float_to && !integer_type(to) {
        return;
    }
    let inner = bare(v);
    let negated = inner.kind() == N::Prefix && matches!(src(inner).as_bytes().first(), Some(b'-' | b'!'));
    let Some(lit) = (if negated { arg(inner).map(bare) } else { Some(inner) }).filter(|l| l.kind() == N::Literal)
    else {
        return;
    };
    let text = src(lit);
    let decimal = !matches!(text.get(..2), Some("0x" | "0o" | "0b"));
    let suffix = [
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64",
    ]
    .into_iter()
    .find(|s| text.ends_with(s) && (decimal || !s.starts_with('f')));
    if !text.starts_with(|c: char| c.is_ascii_digit()) {
        return;
    }
    let digits = suffix
        .and_then(|s| text.strip_suffix(s))
        .unwrap_or(text)
        .trim_end_matches('_');
    let float = suffix.is_some_and(|s| s.starts_with('f')) || decimal && digits.contains(['.', 'e', 'E']);
    let shown = src(v).replace(['(', ')'], "");
    let shown = shown.trim_end_matches('.');
    // A float holds the integer exactly when its bits fit the mantissa.
    let exact = || {
        digits
            .replace('_', "")
            .parse::<u128>()
            .is_ok_and(|v| v != 0 && u128::BITS - v.leading_zeros() <= if to == "f32" { 23 } else { 52 })
    };
    let (kind, literal) = if !float && decimal && float_to && !negated && exact() {
        ("integer", digits)
    } else if suffix.is_none() && !float && !float_to {
        ("integer", shown)
    } else if suffix.is_none() && float && float_to {
        ("float", shown)
    } else if suffix == Some(to) && !float && decimal {
        ("integer", digits)
    } else {
        return;
    };
    // A method call on a negated literal keeps its parentheses. The span holds the parentheses of the cast.
    let method = slice(n, span.end..n.source().len())
        .trim_start()
        .strip_prefix('.')
        .is_some_and(|s| s.starts_with(|c: char| c.is_alphabetic() || c == '_'));
    let edit = if method && literal.starts_with(['-', '!']) {
        format!("({literal}_{to})")
    } else {
        format!("{literal}_{to}")
    };
    out.add(
        "clippy::unnecessary_cast",
        format!("casting {kind} literal to `{to}` is unnecessary"),
        span,
    )
    .replace(MACHINE, edit);
}
