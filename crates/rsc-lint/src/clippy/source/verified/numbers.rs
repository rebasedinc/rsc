use super::*;
use rsc_analysis::{INTEGERS, Ty};

type Branches<'a> = (Node<'a>, Node<'a>, Option<Node<'a>>);

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let mut types = Inferred::new(exports);
    for item in items(root) {
        // Each `if` that follows `else`.
        let mut chained = Vec::new();
        // The innermost function that holds the node, and its stated types once a rule needs them.
        let (mut functions, mut typed): (Vec<Node<'_>>, _) = (Vec::new(), None);
        // Preorder visits a const context and a parenthesized group before the nodes in them.
        let mut consts = Vec::new();
        let mut group: Option<(Span, Span)> = None;
        for n in item.descendants() {
            while functions.last().is_some_and(|f| f.range().end <= n.range().start) {
                functions.pop();
            }
            if function(n) {
                functions.push(n);
            }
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
            let here = n.range();
            let span = group
                .clone()
                .filter(|(_, inner)| *inner == here)
                .map_or(here, |(outer, _)| outer);
            match n.kind() {
                N::Literal => literal(n, out),
                N::Expression => {
                    if let Some(parts) = branches(n) {
                        let nested = chained.contains(&n.range().start);
                        chained.extend(parts.2.map(|next| next.range().start));
                        if let Some(f) = functions.last() {
                            conditional(span, parts, nested, (*f, &mut types), out);
                        }
                    }
                    if !consts.iter().any(|r| r.contains(&n.range().start)) {
                        asserted(n, out);
                    }
                }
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
                    arithmetic(functions.last().copied().unwrap_or(item), n, out);
                    literal_cast(n, span.clone(), out);
                    if let Some(f) = functions.last() {
                        infinities(*f, n, span.clone(), &mut types, out);
                        remainder(*f, n, span.clone(), &mut types, out);
                        stated(root, item, *f, n, span.clone(), &mut typed, out);
                    }
                    // `contains` is not a const function.
                    if !consts.iter().any(|r| r.contains(&n.range().start))
                        && let Some([a, o, b]) = binary(n)
                        && matches!(src(o), "&&" | "||" | "&" | "|")
                    {
                        contains(0, span, a, src(o), b, out);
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

// An `if` that compares two numbers.
fn conditional(
    span: Span,
    (test, yes, no): Branches<'_>,
    nested: bool,
    (f, types): (Node<'_>, &mut Inferred<'_>),
    out: &mut Output,
) {
    let Some([x, cmp, y]) = binary(bare(test)) else { return };
    let Some(no) = no else {
        return step(span, [x, cmp, y], yes, nested, (f, types), out);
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
    let mut shared = || {
        let typed = types.of(f)?;
        typed.ty(x).or_else(|| typed.ty(y))
    };
    let (up, down, to) = match (op(yes, "as"), op(no, "as")) {
        (Some((a, t)), Some((b, u))) if src(t) == src(u) => (unblocked(a), unblocked(b), Some(src(t))),
        _ => (yes, no, None),
    };
    if minus(up, big, little) && minus(down, little, big) {
        difference([big, little], shared(), to, span, out);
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
        .also(rest.range())
        .edit(rest.range(), REVIEW, subtraction(big, little));
        return;
    }
    let from = if unsuffixed(big) {
        format!("{}_{ty}", src(big)).into()
    } else {
        receiver(big)
    };
    let text = format!("{from}.saturating_sub({})", written(little));
    out.add("clippy::implicit_saturating_sub", "manual arithmetic check found", span)
        .replace(MACHINE, if nested { format!("{{ {text} }}") } else { text });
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
fn subtraction(a: Node<'_>, b: Node<'_>) -> String {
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
fn step(
    span: Span,
    [x, cmp, y]: [Node<'_>; 3],
    yes: Node<'_>,
    nested: bool,
    (f, types): (Node<'_>, &mut Inferred<'_>),
    out: &mut Output,
) {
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
    let mut ty = || match types.of(f).and_then(|t| t.ty(target)) {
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
    out.add(rule, message, span)
        .replace(MACHINE, if nested { format!("{{{text} }}") } else { text });
}

// `(x % c + c) % c`, where `x` is a parameter or a local that states its type.
fn remainder(f: Node<'_>, n: Node<'_>, span: Span, types: &mut Inferred<'_>, out: &mut Output) {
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
    let Some(typed) = types.of(f) else { return };
    let locals = typed.locals();
    let Some(local) = locals.at(bare(x).range().start).and_then(|i| locals.get(i)) else {
        return;
    };
    let parameter = || {
        params_of(f).any(|p| {
            child(p, N::Pattern).is_some_and(
                |p| matches!(bound(p).as_slice(), [(name, at)] if *name == local.name && at.range() == p.range()),
            )
        })
    };
    if local.ty.clone().is_some_and(|t| slice(f, t) != "_") || parameter() {
        out.add("clippy::manual_rem_euclid", "manual `rem_euclid` implementation", span)
            .replace(MACHINE, format!("{}.rem_euclid({by})", src(x)));
    }
}

// Each parameter of a function and of the closures in it.
fn params_of(f: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    nodes(f, N::Parameter)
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
            && ty(item, x).is_some_and(|t| integer_type(t) || matches!(t, "f32" | "f64")) =>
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
fn infinities(f: Node<'_>, n: Node<'_>, span: Span, types: &mut Inferred<'_>, out: &mut Output) {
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
    let Some(typed) = types.of(f) else { return };
    let local = |e| {
        identifier(unwrapped(e))
            .then(|| typed.locals().at(unwrapped(e).range().start))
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
            span,
        )
        .replace(MACHINE, format!("{x}.is_infinite()"));
    } else {
        // Both inequalities hold for NaN. An `is_finite` call alone would return false.
        out.add(
            "clippy::manual_is_finite",
            "manually checking if a float is finite",
            span,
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
// A node of a parsed macro argument has offsets from `base`.
fn contains(base: usize, span: Span, a: Node<'_>, o: &str, b: Node<'_>, out: &mut Output) {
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
                base + span.start..base + span.end,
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
        contains(base, rest.range().start..b.range().end, rest, o, b, out);
    }
}

// The condition of `assert!` and `debug_assert!` is authored code, and the driver checks it as other code (cesu8,
// snap, yasna). A parenthesized operation keeps the range of its parentheses, as in the main loop.
fn asserted(n: Node<'_>, out: &mut Output) {
    let (Some(path), Some(g)) = (first(n), child(n, N::TokenTree)) else {
        return;
    };
    if !matches!(src(path).rsplit("::").next(), Some("assert" | "debug_assert"))
        || slice(n, path.range().end..g.range().start).trim() != "!"
    {
        return;
    }
    let Some(tree) = g.parse_expression() else { return };
    let Some(test) = first(tree.root()) else { return };
    let mut group: Option<(Span, Span)> = None;
    for x in test.descendants() {
        let here = x.range();
        if x.kind() == N::Aggregate
            && src(x).starts_with('(')
            && let Some(content) = one(x)
        {
            let outer = group
                .take()
                .filter(|(_, inner)| *inner == here)
                .map_or_else(|| here.clone(), |(outer, _)| outer);
            group = Some((outer, content.range()));
        }
        if let Some([a, o, b]) = binary(x)
            && x.kind() == N::Binary
            && matches!(src(o), "&&" | "||" | "&" | "|")
        {
            let span = group
                .clone()
                .filter(|(_, inner)| *inner == here)
                .map_or(here, |(outer, _)| outer);
            contains(g.range().start, span, a, src(o), b, out);
        }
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

// The rules that read a type that the syntax states: `identity_op` and `unnecessary_cast` to the same type.
// The stated types of each function come from `rsc_analysis::Declared`, built once per function.
fn stated<'a>(
    root: Node<'a>,
    item: Node<'a>,
    f: Node<'a>,
    n: Node<'a>,
    span: Span,
    typed: &mut Option<(Span, rsc_analysis::Declared<'a>)>,
    out: &mut Output,
) {
    use rsc_analysis::{INTEGERS, Type};
    let Some([a, o, b]) = binary(n) else { return };
    let op = src(o);
    let (va, vb) = (value(a), value(b));
    // The literal form of `unnecessary_cast` owns a numeric literal, also a negated one. A byte literal is not one.
    let numeric = |x: Node<'_>| {
        let x = bare(x);
        let x = if x.kind() == N::Prefix {
            arg(x).map_or(x, bare)
        } else {
            x
        };
        x.kind() == N::Literal && src(x).starts_with(|c: char| c.is_ascii_digit())
    };
    let cast = op == "as" && (INTEGERS.contains(&src(b)) || matches!(src(b), "f32" | "f64" | "char")) && !numeric(a);
    let identity =
        matches!(op, "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<<" | ">>") && (va.is_some() || vb.is_some());
    if !cast && !identity {
        return;
    }
    if typed.as_ref().is_none_or(|(r, _)| *r != f.range()) {
        *typed = Some((f.range(), rsc_analysis::Declared::of(root, f)));
    }
    let Some((_, d)) = typed.as_ref() else { return };
    // The parent in the compiler's tree, which has no parentheses. Only a finding needs it.
    let parent = || {
        ancestors(item, n)
            .into_iter()
            .rev()
            .find(|x| !(x.kind() == N::Aggregate && src(*x).starts_with('(') && one(*x).is_some()))
    };
    if cast {
        let to = src(b);
        if d.ty(a) != Some(Type::Stated(to)) {
            return;
        }
        // The pinned rule skips a local whose value calls a function of another crate, which can return an alias.
        let locals = d.locals();
        let owners: Vec<Span> = nodes(root, N::Item)
            .filter(|x| word(*x, "impl") || word(*x, "trait"))
            .map(|x| x.range())
            .collect();
        let free = |name: &str| {
            nodes(root, N::Item).any(|x| {
                function(x)
                    && super::name(x) == Some(name)
                    && !owners
                        .iter()
                        .any(|r| r.start < x.range().start && x.range().end <= r.end)
            })
        };
        let external = nodes(a, N::Path)
            .filter_map(|p| locals.get(locals.at(p.range().start)?)?.value.clone())
            .filter_map(|r| d.node(&r))
            .any(|v| {
                nodes(v, N::Postfix).any(|c| {
                    first(c).is_some_and(|callee| {
                        callee.kind() == N::Path
                            && slice(c, callee.range().end..c.range().end).starts_with('(')
                            && !src(callee).starts_with("Self::")
                            && !free(src(callee))
                    })
                })
            });
        // Removing a cast that holds an unsuffixed literal can change the inference of a method receiver.
        let unsuffixed = nodes(a, N::Literal).any(|l| {
            let text = src(l);
            text.starts_with(|c: char| c.is_ascii_digit())
                && !INTEGERS.iter().chain(&["f32", "f64"]).any(|t| text.ends_with(t))
        });
        if external || unsuffixed && parent().is_some_and(|p| p.kind() == N::Postfix) {
            return;
        }
        let inner = bare(a);
        let above = parent();
        let edit = if above.is_some_and(|p| p.kind() == N::Prefix && src(p).starts_with('&')) {
            format!("{{ {} }}", src(a))
        } else if above.is_some_and(|p| p.kind() == N::Postfix)
            && (inner.kind() == N::Prefix || binary(inner).is_some_and(|[_, o, _]| src(o) == "as"))
            && inner.range() == a.range()
        {
            format!("({})", src(a))
        } else {
            src(a).to_owned()
        };
        out.add(
            "clippy::unnecessary_cast",
            format!("casting to the same type is unnecessary (`{to}` -> `{to}`)"),
            span,
        )
        .replace(MACHINE, edit);
        return;
    }
    let (Some(ta), Some(tb), Some(whole)) = (d.ty(a), d.ty(b), d.ty(n)) else {
        return;
    };
    if !ta.integral() || !tb.integral() {
        return;
    }
    // A mask of all ones of the stated unsigned type is `-1` of the pinned constant evaluation.
    let ones = |v: Option<i128>| match (op, whole, v) {
        ("&", Type::Stated(t), Some(v)) => match super::super::casts::integer(t) {
            Some((false, bits)) if bits < 128 && v == (1i128 << bits) - 1 => Some(-1),
            _ => Some(v),
        },
        _ => v,
    };
    let operator = crate::clippy::BinaryOperator {
        text: op.as_bytes(),
        expanded: false,
    };
    let Some(keep) = crate::clippy::identity_op(operator, ones(va), ones(vb)) else {
        return;
    };
    let kept = if keep == crate::clippy::RetainedOperand::Left {
        a
    } else {
        b
    };
    let hit = out.add("clippy::identity_op", "this operation has no effect", span);
    if src(kept).starts_with('&') || bare(kept).kind() == N::Expression {
        return;
    }
    // The driver wraps a kept operation in parentheses inside another expression, not in a statement or a block.
    let needed =
        bare(kept).kind() == N::Binary && parent().is_some_and(|p| !matches!(p.kind(), N::Statement | N::Block));
    let text = if needed {
        format!("({})", src(kept))
    } else {
        src(kept).to_owned()
    };
    hit.replace(MACHINE, text);
}

// The value of an integer literal, also negated or in parentheses.
fn value(n: Node<'_>) -> Option<i128> {
    let n = bare(n);
    if n.kind() == N::Prefix && src(n).starts_with('-') {
        return value(arg(n)?).map(|v| -v);
    }
    if n.kind() != N::Literal {
        return None;
    }
    let text = src(n).replace('_', "");
    let text = rsc_analysis::INTEGERS
        .iter()
        .find_map(|s| text.strip_suffix(s))
        .unwrap_or(&text);
    let (digits, radix) = match text.get(..2) {
        Some("0x") => (text.get(2..)?, 16),
        Some("0o") => (text.get(2..)?, 8),
        Some("0b") => (text.get(2..)?, 2),
        _ => (text, 10),
    };
    i128::from_str_radix(digits, radix).ok()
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
