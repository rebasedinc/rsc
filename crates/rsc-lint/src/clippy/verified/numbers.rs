use super::*;
use rsc_analysis::{INTEGERS, Ty};

pub(super) const ROWS: &[Row] = &[
    Row(
        "approx_constant excessive_precision",
        Check::Node(&[Form::Literal], literal),
    ),
    Row(
        "implicit_saturating_add implicit_saturating_sub inverted_saturating_sub manual_abs_diff",
        Check::Body(&[Form::If], conditional),
    ),
    Row("manual_clamp min_max", Check::Node(&[Form::Method], clamped)),
    Row(
        "manual_bit_width manual_bits manual_is_power_of_two manual_rotate neg_multiply suspicious_xor_used_as_pow \
         zero_divided_by_zero",
        Check::Node(&[Form::Binary], arithmetic),
    ),
    Row("unnecessary_cast", Check::Node(&[Form::Binary], literal_cast)),
    Row("unnecessary_cast", Check::Body(&[Form::Binary], recast)),
    Row(
        "manual_is_finite manual_is_infinite",
        Check::Body(&[Form::Binary], infinities),
    ),
    Row("manual_rem_euclid", Check::Body(&[Form::Binary], remainder)),
    Row("unused_rounding", Check::Node(&[Form::Method], rounded)),
    Row(
        "manual_range_contains",
        Check::Node(&[Form::Binary], |cx, n, out| {
            let Some([a, o, b]) = binary(n).filter(|[_, o, _]| matches!(src(*o), "&&" | "||" | "&" | "|")) else {
                return;
            };
            let mut found = Output::default();
            contains(cx.span(n), a, src(o), b, &mut found);
            // `contains` is not a const function.
            if !found.0.is_empty() && !cx.parents(n).any(const_context) {
                out.0.append(&mut found.0);
            }
        }),
    ),
];

fn literal<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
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

fn clamped<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(bound) = method(n, "min") else { return };
    let Some(v) = method(bound, "max") else { return };
    let (Some(lo), Some(hi)) = (arg(bound).and_then(integer), arg(n).and_then(integer)) else {
        return;
    };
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

// An `if` that compares two numbers.
fn conditional<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some((test, yes, no)) = branches(n) else { return };
    let Some([x, cmp, y]) = binary(bare(test)) else { return };
    let Some(no) = no else {
        return step(body, n, [x, cmp, y], yes, out);
    };
    let (big, little) = match src(cmp) {
        ">" | ">=" => (x, y),
        "<" | "<=" => (y, x),
        _ => return,
    };
    let (yes, no) = (unblocked(yes), unblocked(no));
    let minus = |v: Node<'_>, a: Node<'_>, b: Node<'_>| {
        op(v, "-").is_some_and(|(l, r)| equal::value(l, a) && equal::value(r, b))
    };
    // Both operands have one type, so a literal has the type of the other one.
    let shared = || body.typed.ty(x).or_else(|| body.typed.ty(y));
    let (up, down, to) = match (op(yes, "as"), op(no, "as")) {
        (Some((a, t)), Some((b, u))) if src(t) == src(u) => (unblocked(a), unblocked(b), Some(src(t))),
        _ => (yes, no, None),
    };
    if minus(up, big, little) && minus(down, little, big) {
        difference([big, little], shared(), to, body.span(n), out);
        return;
    }
    // The branch without the subtraction gives 0.
    let zero = |v: Node<'_>| bare(v).kind() == N::Literal && value(v) == Some(0);
    let (big, little, rest) = match (zero(yes), zero(no)) {
        (true, false) => (little, big, no),
        (false, true) => (big, little, yes),
        _ => return,
    };
    let (kept, inverted) = (minus(rest, big, little), minus(rest, little, big));
    if !(kept || inverted) || effects(big) || effects(little) {
        return;
    }
    let Some(Ty::Std(ty, _)) = shared().filter(|t| matches!(t, Ty::Std(t, _) if unsigned(t))) else {
        return;
    };
    if inverted {
        out.add(
            "clippy::inverted_saturating_sub",
            "inverted arithmetic check before subtraction",
            cmp.range(),
        )
        .edit(rest.range(), REVIEW, subtraction(big, little));
        return;
    }
    let from = if unsuffixed(big) {
        format!("{}_{ty}", src(big)).into()
    } else {
        receiver(big)
    };
    let text = format!("{from}.saturating_sub({})", written(little));
    let chained = body.chained(n).is_some();
    out.add(
        "clippy::implicit_saturating_sub",
        "manual arithmetic check found",
        body.span(n),
    )
    .replace(MACHINE, if chained { format!("{{ {text} }}") } else { text });
}

fn unsigned(ty: &str) -> bool {
    ty.starts_with('u') && INTEGERS.contains(&ty)
}

// A numeric literal that states no type.
pub(super) fn unsuffixed(n: Node<'_>) -> bool {
    let n = bare(n);
    n.kind() == N::Literal
        && src(n).starts_with(|c: char| c.is_ascii_digit())
        && !INTEGERS.iter().chain(&["f32", "f64"]).any(|t| src(n).ends_with(t))
}

// `a - b`, with parentheses around an operand that binds less.
pub(super) fn subtraction(a: Node<'_>, b: Node<'_>) -> String {
    let operator = |n| binary(bare(n)).map_or("", |[_, o, _]| src(o));
    let higher = |o: &str| matches!(o, "" | "*" | "/" | "%" | "as");
    let left = if higher(operator(a)) || operator(a) == "+" {
        written(a)
    } else {
        receiver(a)
    };
    let right = if higher(operator(b)) { written(b) } else { receiver(b) };
    format!("{left} - {right}")
}

// `if a > b { a - b } else { b - a }`. The difference of two signed integers needs a cast to the unsigned type.
fn difference([a, b]: [Node<'_>; 2], ty: Option<Ty>, to: Option<&str>, span: Span, out: &mut Output) {
    let Some(ty) = ty else { return };
    let minor = match (ty.peeled(), to) {
        (Ty::Std("Duration", _), None) => 81,
        (Ty::Std(t, _), None) if unsigned(t) => 60,
        (Ty::Std(t, _), Some(to))
            if INTEGERS.contains(t)
                && t.strip_prefix('i')
                    .is_some_and(|bits| to.strip_prefix('u') == Some(bits)) =>
        {
            60
        }
        _ => return,
    };
    let mut derefs = String::new();
    let mut at = &ty;
    while let Ty::Ref(_, inner) = at {
        derefs.push('*');
        at = inner;
    }
    let (a, b) = if unsuffixed(a) && !unsuffixed(b) {
        (b, a)
    } else {
        (a, b)
    };
    out.add(
        "clippy::manual_abs_diff",
        "manual absolute difference pattern without using `abs_diff`",
        span,
    )
    .since(minor)
    .replace(MACHINE, format!("{}.abs_diff({derefs}{})", receiver(a), written(b)));
}

// `if x > 0 { x -= 1; }` and `if x < u8::MAX { x += 1; }`.
fn step<'a>(body: &Body<'a>, n: Node<'a>, [x, cmp, y]: [Node<'a>; 3], yes: Node<'a>, out: &mut Output) {
    let Some(statement) = one(yes) else { return };
    let Some([target, by, amount]) = one(statement).and_then(binary) else {
        return;
    };
    let (limit, greater) = if equal::code(x, target) {
        (y, ">")
    } else if equal::code(y, target) {
        (x, "<")
    } else {
        return;
    };
    let one = |v: Node<'_>| bare(v).kind() == N::Literal && value(v) == Some(1);
    let down = match src(by) {
        "-=" => one(amount),
        "=" => op(amount, "-").is_some_and(|(l, r)| equal::code(l, target) && one(r)),
        _ => false,
    };
    let up = src(by) == "+=" && one(amount) && unsuffixed(amount) && src(statement).ends_with(';');
    // The limit of a primitive integer type, such as `i8::MIN` or `i8::min_value()`.
    let bound = |name: &str| {
        src(limit)
            .strip_suffix(name)
            .and_then(|t| t.strip_suffix("::"))
            .is_some_and(|t| INTEGERS.contains(&t))
    };
    let ty = || match body.typed.ty(target) {
        Some(Ty::Std(t, _)) if INTEGERS.contains(&t) => Some(t),
        _ => None,
    };
    let text = src(target);
    let (rule, message, call) = if down
        && identifier(target)
        && (src(cmp) == "!=" || src(cmp) == greater)
        && (bound("MIN") || bound("min_value()") || value(limit) == Some(0) && bare(limit).kind() == N::Literal)
        && ty().is_some_and(|t| unsigned(t) || bound("MIN") || bound("min_value()"))
    {
        (
            "clippy::implicit_saturating_sub",
            "implicitly performing saturating subtraction",
            "saturating_sub",
        )
    } else if up && (src(cmp) == "!=" || src(cmp) == if greater == ">" { "<" } else { ">" }) && bound("MAX") {
        (
            "clippy::implicit_saturating_add",
            "manual saturating add detected",
            "saturating_add",
        )
    } else {
        return;
    };
    let text = format!("{text} = {text}.{call}(1);");
    // The body of an `else` keeps its braces.
    let chained = body.chained(n).is_some();
    out.add(rule, message, body.span(n))
        .replace(MACHINE, if chained { format!("{{{text} }}") } else { text });
}

// `(x % c + c) % c`, where `x` is a parameter or a local that states its type.
fn remainder<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let number = |v: Node<'_>| value(v).filter(|v| *v > 0);
    let Some((sum, by)) = op(n, "%") else { return };
    let (Some(by), Some((l, r))) = (number(by), op(sum, "+")) else {
        return;
    };
    let rest = if number(l) == Some(by) { r } else { l };
    let other = if number(l) == Some(by) { l } else { r };
    let Some((x, last)) = op(rest, "%") else { return };
    if number(other) != Some(by) || number(last) != Some(by) || !identifier(bare(x)) {
        return;
    }
    let locals = body.typed.locals();
    let Some(local) = locals.at(bare(x).range().start).and_then(|i| locals.get(i)) else {
        return;
    };
    // Each parameter of the function and of the closures in it.
    let parameter = || {
        nodes(body.function, N::Parameter).any(|p| {
            child(p, N::Pattern).is_some_and(
                |p| matches!(bound(p).as_slice(), [(name, at)] if *name == local.name && at.range() == p.range()),
            )
        })
    };
    if local.ty.clone().is_some_and(|t| slice(n, t) != "_") || parameter() {
        out.add(
            "clippy::manual_rem_euclid",
            "manual `rem_euclid` implementation",
            body.span(n),
        )
        .replace(MACHINE, format!("{}.rem_euclid({by})", src(x)));
    }
}

fn arithmetic<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some([a, s, b]) = binary(n) else { return };
    let ty = |key| cx.inner.and_then(|f| ty(f, key));
    let (x, y) = (src(a), src(b));
    match src(s) {
        "-" if x.ends_with("::BITS") => {
            if let Some(v) = method(b, "leading_zeros")
                && ty(src(v)) == x.strip_suffix("::BITS")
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
                && integer_type(t)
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
                && let Some(width) = ty(src(v))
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
        "/" if matches!(x, "0.0" | "0.0f32" | "0.0f64") && y == "0.0" => {
            out.add(
                "clippy::zero_divided_by_zero",
                "constant division of `0.0` with `0.0` will always result in NaN",
                n.range(),
            );
        }
        // The pinned rule needs a primitive number. Another type can define `Mul` in its own way (fraction).
        "*" if y == "-1"
            && a.kind() == N::Path
            && ty(x).is_some_and(|t| integer_type(t) || matches!(t, "f32" | "f64")) =>
        {
            out.add(
                "clippy::neg_multiply",
                "this multiplication by -1 can be written more succinctly",
                n.range(),
            )
            .replace(MACHINE, format!("-{x}"));
        }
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

// One local that is compared with both infinities. The constants can stand on each side.
fn infinities<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some([a, o, b]) = binary(n) else { return };
    let (Some([v, l, lo]), Some([w, r, hi])) = (binary(unwrapped(a)), binary(unwrapped(b))) else {
        return;
    };
    let infinite = match (src(l), src(o), src(r)) {
        ("==", "||", "==") => true,
        ("!=", "&&", "!=") => false,
        _ => return,
    };
    let sides = [(v, lo), (w, hi)].map(|(x, y)| match (infinity(x), infinity(y)) {
        (None, Some(positive)) => Some((x, positive)),
        (Some(positive), None) => Some((y, positive)),
        _ => None,
    });
    let [Some((x, first)), Some((y, second))] = sides else {
        return;
    };
    if first == second {
        return;
    }
    let local = |e| {
        identifier(unwrapped(e))
            .then(|| body.typed.locals().at(unwrapped(e).range().start))
            .flatten()
    };
    if local(x).is_none() || local(x) != local(y) {
        return;
    }
    let x = src(x);
    if infinite {
        out.add(
            "clippy::manual_is_infinite",
            "manually checking if a float is infinite",
            body.span(n),
        )
        .replace(MACHINE, format!("{x}.is_infinite()"));
    } else {
        // Both inequalities hold for NaN. An `is_finite` call alone would return false.
        out.add(
            "clippy::manual_is_finite",
            "manually checking if a float is finite",
            body.span(n),
        )
        .replace(REVIEW, format!("!{x}.is_infinite()"));
    }
}

// Whether a constant of a float type is the positive infinity. Another expression gives none. `Self::INFINITY` can
// belong to another type (sqlx-postgres).
fn infinity(n: Node<'_>) -> Option<bool> {
    let n = unwrapped(n);
    if let Some(("-", x)) = references::prefix(n) {
        return infinity(x).map(|positive| !positive);
    }
    let (ty, name) = src(n).rsplit_once("::")?;
    match (ty.rsplit("::").next(), name) {
        (Some("f32" | "f64"), "INFINITY") => Some(true),
        (Some("f32" | "f64"), "NEG_INFINITY") => Some(false),
        _ => None,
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
    let int = INTEGERS.iter().find_map(|t| digits.strip_suffix(t)).unwrap_or(digits);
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

// Casts of numeric literals use a suffix. A suffixed expression in parentheses or with `!` keeps its type.
fn cast_literal(v: Node<'_>) -> Option<Node<'_>> {
    let inner = unwrapped(v);
    let lit = if inner.kind() == N::Prefix && src(inner).starts_with(['-', '!']) {
        unwrapped(arg(inner)?)
    } else {
        inner
    };
    (lit.kind() == N::Literal
        && src(lit).starts_with(|c: char| c.is_ascii_digit())
        && (!src(v).contains(['(', '!']) || unsuffixed(lit)))
    .then_some(lit)
}

// The pinned `unnecessary_cast` to the type of the value.
fn recast<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some([a, o, b]) = binary(n) else { return };
    if src(o) != "as" {
        return;
    }
    if src(b).starts_with('*') {
        pointer_cast(body, n, [a, b], out);
        return;
    }
    let to = src(b);
    if !integer_type(to) && !matches!(to, "f32" | "f64" | "char" | "bool") || cast_literal(a).is_some() {
        return;
    }
    if body.standard(a) != Some(to) {
        return;
    }
    if body.typed.aliased(a) || fixes_receiver(body, n, unwrapped(a)) {
        return;
    }
    let parent = body.around(n).next();
    let above = parent.map(|p| p.kind());
    let inner = bare(a);
    let cast = op(inner, "as").is_some();
    let edit = if parent.is_some_and(|p| p.kind() == N::Prefix && src(p).starts_with('&')) {
        format!("{{ {} }}", src(a))
    } else if cast && above == Some(N::Prefix)
        || matches!(inner.kind(), N::Binary | N::Prefix) && above == Some(N::Postfix)
    {
        format!("({})", src(a))
    } else {
        src(a).to_owned()
    };
    out.add(
        "clippy::unnecessary_cast",
        format!("casting to the same type is unnecessary (`{to}` -> `{to}`)"),
        body.span(n),
    )
    .replace(MACHINE, edit);
}

// A cast can select an overload before a method call. Removing it can leave the receiver ambiguous (E0282).
fn fixes_receiver<'a>(body: &Body<'a>, n: Node<'a>, value: Node<'a>) -> bool {
    if !matches!(value.kind(), N::Postfix | N::Binary | N::Prefix) || !nodes(value, N::Literal).any(unsuffixed) {
        return false;
    }
    if let Some(receiver) = value.method_receiver()
        && let Some(method) = method_name(value)
        && let Some(ty) = body.typed.ty(receiver)
        && body.typed.method(&ty, method).is_some_and(|m| m.inherent)
    {
        return false;
    }
    let mut inferred = false;
    let at = n.range().start;
    let mut value = n;
    for p in body.around(n) {
        match form(p) {
            Form::Method if p.method_receiver().is_some_and(|r| r.range().contains(&at)) => return inferred,
            Form::Method | Form::Call => {
                // A stated type or an argument that cannot affect the output ends inference.
                if first(p)
                    .and_then(|f| child(f, N::Generics))
                    .is_some_and(|args| !nodes(args, N::Type).any(|ty| src(ty) == "_"))
                    || body
                        .formal(p, value)
                        .is_some_and(|(item, input)| !passes_type(item, input))
                {
                    return false;
                }
                inferred = true;
            }
            Form::Binary => {
                if let Some([a, o, b]) = binary(p)
                    && src(o) != "as"
                {
                    let other = if a.range().contains(&at) { b } else { a };
                    inferred |= !recursion::primitive(body.typed, other);
                }
            }
            Form::Statement if word(p, "let") => {
                let tail = body.parents(p).next().and_then(result);
                if tail
                    .and_then(|t| body.declaration(t))
                    .is_none_or(|d| !p.range().contains(&d.start))
                {
                    return false;
                }
                inferred = true;
            }
            Form::If | Form::Match | Form::Loop => inferred = true,
            _ => {}
        }
        value = p;
    }
    false
}

// The same parameter must occur in the input and the result of a generic wrapper.
fn passes_type(item: Node<'_>, input: Node<'_>) -> bool {
    let (Some(args), Some(output)) = (child(item, N::Generics), child(item, N::Type)) else {
        return false;
    };
    nodes(args, N::TypeParameter)
        .filter_map(name)
        .any(|s| token(input, s).is_some() && token(output, s).is_some())
}

// The same rule for a raw pointer. The target states an intent when its pointee is `_`, an alias or a type below a `cfg`.
fn pointer_cast<'a>(body: &Body<'a>, n: Node<'a>, [a, b]: [Node<'a>; 2], out: &mut Output) {
    let typed = body.typed;
    let Some(to) = child(b, N::Type) else { return };
    let gated = || child(to, N::Path).and_then(|p| body.gated(p)) == Some(true);
    let intent = || src(to).starts_with(['_', '<']) || typed.is_alias(to) || gated();
    if let Some(ty) = typed.ty(b).filter(|ty| typed.ty(a).as_ref() == Some(ty) && !intent())
        && let Some(shown) = typed.display_paths(&ty)
    {
        let span = body.span(n);
        let edit = if span != n.range() && op(a, "as").is_some() {
            format!("({})", src(a))
        } else {
            src(a).to_owned()
        };
        out.add(
            "clippy::unnecessary_cast",
            format!("casting raw pointers to the same type and constness is unnecessary (`{shown}` -> `{shown}`)"),
            span,
        )
        .replace(REVIEW, edit);
    }
}

// The value of an integer literal, also negated or in parentheses.
pub(super) fn value(n: Node<'_>) -> Option<i128> {
    let n = bare(n);
    if n.kind() == N::Prefix && src(n).starts_with('-') {
        return value(arg(n)?).map(|v| -v);
    }
    if n.kind() != N::Literal {
        return None;
    }
    let text = src(n).replace('_', "");
    let text = INTEGERS.iter().find_map(|s| text.strip_suffix(s)).unwrap_or(&text);
    let (digits, radix) = match text.get(..2) {
        Some("0x") => (text.get(2..)?, 16),
        Some("0o") => (text.get(2..)?, 8),
        Some("0b") => (text.get(2..)?, 2),
        _ => (text, 10),
    };
    i128::from_str_radix(digits, radix).ok()
}

// Keep the entire number when changing its suffix. Removing the sign, radix, fraction or exponent changes the value.
fn literal_cast<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some([v, o, t]) = binary(n) else { return };
    let to = src(t);
    let float_to = matches!(to, "f32" | "f64");
    if src(o) != "as" || !float_to && !integer_type(to) {
        return;
    }
    let Some(lit) = cast_literal(v) else { return };
    let text = src(lit);
    let decimal = !matches!(text.get(..2), Some("0x" | "0o" | "0b"));
    let suffix = INTEGERS
        .into_iter()
        .chain(["f32", "f64"])
        .find(|s| text.ends_with(s) && (decimal || !s.starts_with('f')));
    let float = suffix.is_some_and(|s| s.starts_with('f')) || decimal && text.contains(['.', 'e', 'E']);
    let exact = !float && float_to && !src(v).contains(['(', '!']) && casts::exact(v, to);
    if !exact && (float != float_to || suffix.is_some_and(|s| s != to)) {
        return;
    }
    let kind = if float { "float" } else { "integer" };
    let shown = src(v).replace(['(', ')'], "");
    let literal = shown
        .trim_end()
        .strip_suffix(suffix.unwrap_or(""))
        .unwrap_or(&shown)
        .trim_end_matches(['_', '.']);
    // A method call on a negated literal keeps its parentheses. The span holds the parentheses of the cast.
    let span = cx.span(n);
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

// `1f32.round()` is `1f32`.
fn rounded<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let value = n
        .method_receiver()
        .filter(|v| v.kind() == N::Literal && arg(n).is_none());
    let (Some(text), Some(name @ ("ceil" | "floor" | "round"))) = (value.map(src), method_name(n)) else {
        return;
    };
    let digits = text.strip_suffix("f32").or_else(|| text.strip_suffix("f64"));
    let value = digits.and_then(|d| d.replace('_', "").parse::<f64>().ok());
    if value.is_some_and(|v| v.fract() == 0.0) {
        let message = format!("used the `{name}` method with a whole number float");
        out.add("clippy::unused_rounding", message, n.range())
            .replace(MACHINE, text.to_owned());
    }
}
