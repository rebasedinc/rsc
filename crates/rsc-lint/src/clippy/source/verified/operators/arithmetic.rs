//! The rules on an operation of numbers: a method that does the same, and operations that a crate can forbid.

use super::comparisons::operands;
use super::identity::peeled;
use super::*;

/// The value of an integer literal.
pub(super) fn literal(body: &Body<'_, '_, '_>, n: Node<'_>) -> Option<u128> {
    let n = unwrapped(n);
    let digits = n.kind() == N::Literal && src(n).starts_with(|c: char| c.is_ascii_digit());
    body.typed.value(n).filter(|_| digits)
}

/// Whether an operand comes from a macro.
fn expanded(n: Node<'_>) -> bool {
    called(unwrapped(n)).is_some()
}

/// Whether the expressions name the same local.
fn local(body: &Body<'_, '_, '_>, a: Node<'_>, b: Node<'_>) -> bool {
    let locals = body.typed.locals();
    let [a, b] = [a, b].map(|n| {
        Some(unwrapped(n))
            .filter(|n| identifier(*n))
            .and_then(|n| locals.at(n.range().start))
    });
    a.is_some() && a == b
}

/// The pinned `needless_bitwise_bool`: `a & !b`.
pub(super) fn lazy(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let sign = match o.sign {
        "&" => "&&",
        "|" => "||",
        _ => return,
    };
    let right = unwrapped(o.right);
    let computed = match right.kind() {
        N::Binary => binary(right).is_some_and(|[_, o, _]| src(o) != "as"),
        N::Prefix => !src(right).starts_with('&'),
        N::Postfix => src(right).ends_with(')'),
        _ => false,
    };
    let boolean = |n| matches!(body.typed.ty(n), Some(Ty::Std("bool", _)));
    if computed && (boolean(o.left) || boolean(o.right)) && !effects(o.right) {
        out.add(
            "clippy::needless_bitwise_bool",
            "use of bitwise operator instead of lazy operator between booleans",
            o.span.clone(),
        )
        .replace(MACHINE, format!("{} {sign} {}", src(o.left), src(o.right)));
    }
}

/// The type of the value of an operation: the type of its operands or of an operation around it, the one that its place
/// states, or the one that Rust gives a number in a statement of its own.
fn settled(body: &Body<'_, '_, '_>, o: &Operation<'_>, ty: &'static str) -> Option<&'static str> {
    let joins = |p: &Node<'_>| {
        let path = binary(*p).and_then(|[_, sign, _]| operation(src(sign)));
        path.is_some_and(|path| path.starts_with("ops::") && !path.starts_with("ops::Sh"))
    };
    let whole = body.around(o.node).take_while(joins).last().unwrap_or(o.node);
    let stated = || match body.typed.expected(whole)?.ty {
        Ty::Std(name, _) => Some(name),
        _ => body.typed.number(whole).and_then(closed),
    };
    let free = || {
        let statement = ancestors(body.function, o.node)
            .into_iter()
            .rev()
            .find(|p| bare(*p).range() == p.range());
        let unused = |s: Node<'_>| s.kind() == N::Statement && child(s, N::Pattern).is_none_or(|p| src(p) == "_");
        statement
            .is_some_and(unused)
            .then_some(if integral(ty) { "i32" } else { "f64" })
    };
    closed(ty).or_else(stated).or_else(free)
}

/// The pinned `manual_midpoint`: `(a + b) / 2`.
pub(super) fn midpoint(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let half = |n: Node<'_>, number: f64| {
        let n = unwrapped(n);
        n.kind() == N::Literal && body.typed.evaluated(n, None) == Some(Value::Float(number))
    };
    let sum = match o.sign {
        "/" if literal(body, o.right) == Some(2) || half(o.right, 2.0) => o.left,
        "*" if half(o.left, 0.5) => o.right,
        "*" if half(o.right, 0.5) => o.left,
        ">>" if literal(body, o.right) == Some(1) => o.left,
        _ => return,
    };
    let Some((a, b)) = op(unwrapped(sum), "+").filter(|_| !expanded(o.left) && !expanded(o.right)) else {
        return;
    };
    let plain = |n: Node<'_>| op(unwrapped(n), "+").is_none() && literal(body, n) != Some(1);
    let Some([ty, other]) = numbers(body, [a, b]).filter(|_| plain(a) && plain(b)) else {
        return;
    };
    let borrowed = [a, b].iter().any(|n| body.typed.ty(*n).is_some_and(|t| t.is_ref()));
    let Some(ty) = settled(body, o, ty).filter(|_| ty == other && !borrowed) else {
        return;
    };
    if o.sign == ">>" && !ty.starts_with('u') {
        return;
    }
    out.add(
        "clippy::manual_midpoint",
        "manual implementation of `midpoint` which can overflow",
        o.span.clone(),
    )
    .since(if ty.starts_with('i') { 87 } else { 85 })
    .replace(MACHINE, format!("{ty}::midpoint({}, {})", written(a), written(b)));
}

/// The pinned `manual_is_multiple_of`: `a % b == 0`.
pub(super) fn multiple(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let zero = |n| body.typed.integer(n) == Some(0) && body.typed.fixed(n);
    let value = match o.sign {
        "==" | "!=" | ">" if zero(o.right) => o.left,
        "==" | "!=" | "<" if zero(o.left) => o.right,
        _ => return,
    };
    let remainder = op(unwrapped(value), "%");
    let Some((a, b)) = remainder.filter(|(a, b)| unwrapped(*b).kind() != N::Literal && body.stated(*a)) else {
        return;
    };
    let ty = body.typed.ty(b);
    let Some(number) = body.typed.number(a).filter(|t| t.starts_with('u')) else {
        return;
    };
    // The type of the divisor can come from the dividend. Only a reference to a number divides a number, unless the
    // crate states another operator.
    let other = || {
        body.exports
            .types
            .is_none_or(|t| !t.implementations(&Ty::Std(number, Vec::new()), "ops::Rem").is_empty())
    };
    let divides = match numbers(body, [a, b]) {
        Some([_, divisor]) => divisor.starts_with('u'),
        None => matches!(&ty, Some(Ty::Ref(false, v)) if **v == Ty::Unknown) && !other(),
    };
    if !divides {
        return;
    }
    let not = if o.sign == "==" { "" } else { "!" };
    let hit = out.add(
        "clippy::manual_is_multiple_of",
        "manual implementation of `.is_multiple_of()`",
        o.span.clone(),
    );
    let stars = "*".repeat(ty.map_or(0, |t| layers(&t)));
    let divisor = if stars.is_empty() { written(b) } else { receiver(b) };
    hit.replace(
        MACHINE,
        format!("{not}{}.is_multiple_of({stars}{divisor})", receiver(a)),
    );
}

/// The pinned `manual_isolate_lowest_one`: `x & x.wrapping_neg()`.
pub(super) fn lowest(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    if o.sign != "&" {
        return;
    }
    for (base, negated) in [(o.left, o.right), (o.right, o.left)] {
        let negated = unwrapped(negated);
        let (inner, signed) = match prefix(negated) {
            Some(("-", inner)) => (inner, true),
            _ => match method(negated, "wrapping_neg").filter(|_| arg(negated).is_none()) {
                Some(inner) => (inner, false),
                None => continue,
            },
        };
        let get = |n| method(unwrapped(n), "get").filter(|_| arg(unwrapped(n)).is_none());
        let (base, inner, end) = match (get(base), get(inner)) {
            (Some(base), Some(inner)) => (base, inner, ".get()"),
            _ => (base, inner, ""),
        };
        let number = match body.typed.ty(base) {
            Some(Ty::Std("NonZero", args)) if !end.is_empty() => match args.as_slice() {
                [Ty::Std(name, _)] => Some(*name),
                _ => None,
            },
            Some(Ty::Std(name, _)) if end.is_empty() => Some(name),
            _ => None,
        };
        let fits = number.is_some_and(|t| INTEGERS.contains(&t) && (!signed || t.starts_with('i')));
        if fits && local(body, base, inner) {
            out.add(
                "clippy::manual_isolate_lowest_one",
                "manual implementation of `isolate_lowest_one`",
                o.span.clone(),
            )
            .replace(MACHINE, format!("{}.isolate_lowest_one(){end}", receiver(base)));
            return;
        }
    }
}

/// The pinned `decimal_bitwise_operands`: a decimal literal from 10 on that is neither a power of two nor one less, such
/// as `224`, but not `63`.
pub(super) fn decimal(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    if !matches!(o.sign, "&" | "|" | "^") {
        return;
    }
    for operand in [o.left, o.right] {
        let mut n = unwrapped(operand);
        // Each step enters a child, so the depth of the tree bounds the loop.
        while let Some(next) = match n.kind() {
            N::Block => result(n),
            N::Prefix => prefix(n).map(|(_, v)| v),
            N::Binary => binary(n).filter(|[_, o, _]| src(*o) == "as").map(|[v, _, _]| v),
            _ => None,
        } {
            n = unwrapped(next);
        }
        let Some(value) = literal(body, n) else { continue };
        let decimal = !matches!(src(n).get(..2), Some("0x" | "0o" | "0b"));
        let round = value.is_power_of_two() || value.wrapping_add(1).is_power_of_two();
        if decimal && value > 9 && !round {
            out.add(
                "clippy::decimal_bitwise_operands",
                "using decimal literal for bitwise operation",
                n.range(),
            );
        }
    }
}

/// Whether an expression is an operation on floats.
fn floats(body: &Body<'_, '_, '_>, n: Node<'_>) -> bool {
    let float = |n| body.typed.number(n).is_some_and(floating);
    if let Some([a, o, b]) = binary(n) {
        let sign = src(o).trim_end_matches('=');
        return operation(sign).is_some_and(|path| path.starts_with("ops::")) && float(a) && float(b);
    }
    let negated = prefix(n).is_some_and(|(o, value)| o == "-" && float(value));
    negated && !(body.typed.evaluated(n, None).is_some() && body.typed.fixed(n))
}

/// Whether an operation has an operand of an unknown type. The driver reports the outermost operation, so a rule cannot
/// tell whether it reports one inside this one.
fn open(body: &Body<'_, '_, '_>, n: Node<'_>) -> bool {
    let sides = if let Some((_, value)) = prefix(n).filter(|(o, _)| *o == "-") {
        [value, value]
    } else if let Some([a, sign, b]) = binary(n) {
        let path = operation(src(sign).trim_end_matches('='));
        let Some(_) = path.filter(|path| path.starts_with("ops::")) else {
            return false;
        };
        [a, b]
    } else {
        return false;
    };
    operands(body, sides).is_none()
}

/// The pinned `float_arithmetic`, which reports the outermost operation outside constants.
pub(super) fn floating_point(body: &Body<'_, '_, '_>, n: Node<'_>, out: &mut Output) {
    let around = |p| floats(body, p) || open(body, p);
    let inner = || body.compiled(n) || ancestors(body.function, n).into_iter().any(around);
    if floats(body, n) && !inner() {
        out.add(
            "clippy::float_arithmetic",
            "floating-point arithmetic detected",
            body.span(n),
        );
    }
}

/// The value of an integer literal, also after an operator, or of a constant.
fn digits(body: &Body<'_, '_, '_>, n: Node<'_>) -> Option<u128> {
    let mut at = unwrapped(n);
    // Each step enters a child, so the depth of the tree bounds the loop.
    while let Some((_, value)) = prefix(at).filter(|(o, _)| !o.starts_with('&')) {
        at = unwrapped(value);
    }
    literal(body, at).or_else(|| constants::bits(body.typed.evaluated(n, None)?))
}

/// The operation that can overflow, panic or run code of a type, or the divisor of a method that can panic.
fn risk<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>) -> Option<Node<'a>> {
    let typed = body.typed;
    let local = |n| typed.evaluated(n, None).is_some() && typed.fixed(n);
    // The path of a type, as the settings write it.
    let named = |ty: &Ty| match ty {
        Ty::Local(file, start, _) => body.exports.definition(*file, *start).and_then(name).map(str::to_owned),
        Ty::Param(name) => Some(name.clone()),
        ty => typed
            .display_paths(ty)
            .map(|t| t.split('<').next().unwrap_or_default().to_owned()),
    };
    let wraps = |ty: &Ty| matches!(ty, Ty::Std("Saturating" | "Wrapping", _));
    let float = |ty: &Ty| matches!(ty, Ty::Std("f32" | "f64", _));
    let all = body.config.strings("arithmetic-side-effects-allowed");
    if let Some((_, value)) = prefix(n).filter(|(o, _)| *o == "-") {
        let [ty, _] = operands(body, [value, value])?;
        let known =
            typed.evaluated(value, None).is_some() || digits(body, peeled(value)).is_some() || hidden(body, value);
        let ty = ty.peeled();
        let own = named(ty)?;
        let allowed = body.config.strings("arithmetic-side-effects-allowed-unary");
        let skipped = known || float(ty) || wraps(ty) || all.iter().chain(&allowed).any(|t| *t == own);
        return (!skipped).then_some(n);
    }
    let (sign, a, b) = if let Some([a, sign, b]) = binary(n) {
        (src(sign).trim_end_matches('='), a, b)
    } else {
        let (name, own, value) = (method_name(n)?, n.method_receiver()?, arg(n)?);
        let sign = match name.trim_end_matches("_assign") {
            "add" => "+",
            "sub" => "-",
            "mul" => "*",
            "div" => "/",
            "rem" => "%",
            "saturating_div" | "wrapping_div" | "wrapping_rem" | "wrapping_rem_euclid" => "",
            _ => return None,
        };
        if local(own) || !typed.number(own).is_some_and(integral) {
            return None;
        }
        if sign.is_empty() {
            return Some(value).filter(|v| digits(body, peeled(*v)).unwrap_or(0) == 0 && !hidden(body, *v));
        }
        (sign, own, value)
    };
    operation(sign).filter(|path| path.starts_with("ops::") && !path.starts_with("ops::Bit") && !local(n))?;
    let borrowed = [a, b].iter().any(|n| peeled(*n).range() != n.range());
    let sides = [a, b].map(|n| body.initial(peeled(n)));
    let types = operands(body, sides)?.map(|t| t.peeled().clone());
    if sides.iter().any(|n| hidden(body, *n)) {
        return None;
    }
    let [left, right] = &types;
    let (values, division) = (sides.map(|n| digits(body, n)), matches!(sign, "/" | "%"));
    let nonzero =
        |ty: &Ty| matches!(ty, Ty::Std("NonZero", args) if matches!(args[..], [Ty::Std(t, _)] if t.starts_with('u')));
    let [x, y] = [named(left)?, named(right)?];
    let paired = body.config.pairs("arithmetic-side-effects-allowed-binary");
    let paired = paired
        .iter()
        .any(|[a, b]| (*a == x || *a == "*") && (*b == y || *b == "*"));
    let text = left == &Ty::Std("String", Vec::new()) && matches!(right, Ty::Std("String" | "str", _));
    // `n.get() - 1` on a `NonZero`.
    let positive = || {
        method(sides[0], "get")
            .and_then(|n| typed.ty(n))
            .is_some_and(|t| nonzero(t.peeled()))
    };
    if paired
        || text
        || all.iter().any(|t| *t == x || *t == y)
        || float(left) && left == right
        || division && nonzero(right)
        || !division && wraps(left)
        || sign == "-" && values[1] == Some(1) && positive()
    {
        return None;
    }
    // `1000_u64 + u64::from(x)` for an `x: u8`.
    let fits = |i: usize| {
        let other = unwrapped(sides[1 - i]);
        let source = match binary(other) {
            Some([value, o, _]) => (src(o) == "as").then_some(value),
            None => arg(other).filter(|_| first(other).and_then(leaf) == Some("from")),
        }?;
        let (0, most) = typed.limits(&Ty::Std(typed.number(source)?, Vec::new()))? else {
            return None;
        };
        let result = match sign {
            "+" => values[i]?.checked_add(most),
            "*" => values[i]?.checked_mul(most),
            _ => None,
        }?;
        let (0, greatest) = typed.limits(&types[i])? else {
            return None;
        };
        (greatest > u8::MAX.into() && result <= greatest).then_some(())
    };
    if fits(0).or_else(|| fits(1)).is_some() {
        return None;
    }
    if types
        .iter()
        .all(|t| matches!(t, Ty::Std(name, _) if INTEGERS.contains(name)))
    {
        let safe = match values {
            _ if sign.starts_with(['<', '>']) => true,
            [None, Some(n)] if division => n != 0,
            [None, Some(n)] | [Some(n), None] => match sign {
                "+" | "-" => n == 0,
                "*" => n <= 1,
                _ => false,
            },
            [Some(_), Some(_)] => !borrowed,
            _ => false,
        };
        return (!safe).then_some(n);
    }
    Some(n)
}

/// The pinned `arithmetic_side_effects`, which reports the outermost operation outside constants.
pub(super) fn risky<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    let rule = "clippy::arithmetic_side_effects";
    if body.exports.on(rule, n.range().start) == Some(false) {
        return;
    }
    let within = |r: Node<'_>| r.range().start <= n.range().start && n.range().end <= r.range().end;
    let holds = |p| open(body, p) || risk(body, p).is_some_and(within);
    if let Some(found) =
        risk(body, n).filter(|_| !body.compiled(n) && !ancestors(body.function, n).into_iter().any(holds))
    {
        out.add(
            rule,
            "arithmetic operation that can potentially result in unexpected side-effects",
            body.span(found),
        );
    }
}

/// The pinned `duration_subsec`: `t.subsec_nanos() / 1_000`.
pub(super) fn subsecond(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let call = unwrapped(o.left);
    let (Some(name), Some(value)) = (method_name(call).filter(|_| o.sign == "/"), call.method_receiver()) else {
        return;
    };
    let number = body.typed.integer(o.right).filter(|_| body.typed.fixed(o.right));
    let function = match (name, number) {
        ("subsec_micros", Some(1_000)) | ("subsec_nanos", Some(1_000_000)) => "subsec_millis",
        ("subsec_nanos", Some(1_000)) => "subsec_micros",
        _ => return,
    };
    if body
        .typed
        .ty(value)
        .is_some_and(|t| matches!(t.peeled(), Ty::Std("Duration", _)))
    {
        out.add(
            "clippy::duration_subsec",
            format!("calling `{function}()` is more concise than this calculation"),
            o.span.clone(),
        )
        .replace(MACHINE, format!("{}.{function}()", src(value)));
    }
}

/// The pinned `integer_division` and `integer_division_remainder_used`.
pub(super) fn divided(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let sign = o.sign.strip_suffix('=').unwrap_or(o.sign);
    if !matches!(sign, "/" | "%") {
        return;
    }
    let sides = [o.left, o.right];
    let types = sides.map(|n| body.typed.number(n).is_some_and(integral));
    let plain = |n: Node<'_>| !body.typed.ty(n).is_some_and(|t| t.is_ref()) && !src(unwrapped(n)).starts_with('&');
    let nonzero = matches!(body.typed.ty(o.right), Some(Ty::Std("NonZero", _)));
    if o.sign == "/" && types[0] && (types[1] || nonzero) && sides.into_iter().all(plain) {
        out.add("clippy::integer_division", "integer division", o.span.clone());
    }
    if types == [true, true] {
        out.add(
            "clippy::integer_division_remainder_used",
            format!("use of `{sign}` has been disallowed in this context"),
            o.span.clone(),
        );
    }
}

/// The pinned `modulo_one` and `modulo_arithmetic`.
pub(super) fn remainder(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    if !matches!(o.sign, "%" | "%=") {
        return;
    }
    let types = numbers(body, [o.left, o.right]);
    let ty = types.and_then(|[ty, _]| closed(ty));
    let value = |n| body.typed.evaluated(n, ty);
    let integer = types.is_some_and(|[a, b]| integral(a) && integral(b));
    if o.sign == "%" && integer {
        let message = match value(o.right) {
            Some(Value::Integer(-1)) => "any number modulo -1 will panic/overflow or result in 0",
            Some(Value::Integer(1)) => "any number modulo 1 will be 0",
            _ => "",
        };
        if !message.is_empty() {
            out.add("clippy::modulo_one", message, o.span.clone());
        }
    }
    // A result that the code compares with zero does not depend on the sign.
    let zero = |p: Node<'_>| {
        let sides = binary(p).filter(|[_, o, _]| matches!(src(*o), "==" | "!="));
        let zero = |n| body.typed.integer(n) == Some(0) && body.typed.fixed(n);
        sides.is_some_and(|[a, _, b]| zero(a) || zero(b))
    };
    if o.sign == "%"
        && body.config.boolean("allow-comparison-to-zero").unwrap_or(true)
        && body.around(o.node).next().is_some_and(zero)
    {
        return;
    }
    let negative = |value: &Value| match value {
        Value::Integer(number) => Some((*number < 0, number.to_string())),
        Value::Float(number) => Some((*number < 0.0, format!("{number:.3}"))),
        _ => None,
    };
    if hidden(body, o.left) || hidden(body, o.right) {
        return;
    }
    let signs = [o.left, o.right].map(|n| value(n).as_ref().and_then(negative));
    let message = match signs {
        [Some((a, x)), Some((b, y))] if a != b => {
            format!("you are using modulo operator on constants with different signs: `{x} % {y}`")
        }
        [Some(_), Some(_)] => return,
        _ => {
            let signed = body.typed.number(o.left).is_some_and(|t| !t.starts_with('u'));
            if !signed || body.typed.ty(o.left).is_some_and(|t| t.is_ref()) {
                return;
            }
            "you are using modulo operator on types that might have different signs".to_owned()
        }
    };
    out.add("clippy::modulo_arithmetic", message, o.span.clone());
}

/// The pinned `manual_div_ceil`: `(x + (y - 1)) / y`.
pub(super) fn rounded<'a>(body: &Body<'_, '_, 'a>, o: &Operation<'a>, out: &mut Output) {
    let (sum, by) = (unwrapped(o.left), o.right);
    let equal = |n| equal::typed(body, n, by);
    // `y - 1`, where `y` is the divisor.
    let less = |n: Node<'a>| op(unwrapped(n), "-").is_some_and(|(y, one)| literal(body, one) == Some(1) && equal(y));
    let negated = |n: Node<'a>| prefix(unwrapped(n)).filter(|(o, _)| *o == "-").map(|(_, v)| v);
    let next = |a: Node<'a>, b: Node<'a>| {
        literal(body, a)
            .and_then(|a| a.checked_add(1))
            .is_some_and(|a| Some(a) == literal(body, b))
    };
    let close = |a: Node<'a>| next(a, by) || negated(a).zip(negated(by)).is_some_and(|(a, b)| next(b, a));
    if o.sign != "/" {
        return;
    }
    let value = if let Some((a, b)) = op(sum, "+") {
        if less(b) || close(b) {
            a
        } else if less(a) || close(a) {
            b
        } else {
            return;
        }
    } else if let Some((a, b)) = op(sum, "-") {
        match op(unwrapped(a), "+") {
            Some((x, y)) if literal(body, b) == Some(1) && equal(y) => x,
            _ if negated(by).is_some_and(|by| next(by, b)) => a,
            _ => return,
        }
    } else if method_name(sum) == Some("next_multiple_of") {
        match (sum.method_receiver(), arg(sum)) {
            (Some(x), Some(y)) if equal(y) => x,
            _ => return,
        }
    } else {
        let mut parts = sum.child_nodes();
        match (parts.next(), parts.next(), parts.next()) {
            (Some(path), Some(x), Some(y))
                if leaf(path) == Some("next_multiple_of")
                    && matches!(body.typed.qualifier(path), Ty::Std(t, _) if INTEGERS.contains(&t))
                    && equal(y) =>
            {
                x
            }
            _ => return,
        }
    };
    let types = [value, by].map(|n| body.typed.number(n));
    let open = |ty: Option<&str>| ty.is_some_and(|t| t.starts_with('{'));
    let ty = match types {
        [Some(a), Some(b)] if integral(a) && integral(b) => {
            closed(a).or_else(|| closed(b)).or_else(|| settled(body, o, a))
        }
        _ => None,
    };
    let Some(ty) = ty.filter(|t| t.starts_with('u') || body.exports.facts.feature("int_roundings")) else {
        return;
    };
    let mut text = receiver(value).into_owned();
    // A literal needs its type before a method.
    let digits = unwrapped(negated(value).unwrap_or(value));
    if digits.kind() == N::Literal && open(body.typed.number(digits)) {
        let end = text.len() - usize::from(text.starts_with('(') && text.ends_with(')'));
        text.insert_str(end, &format!("_{ty}"));
    }
    let borrowed = body.typed.ty(by).is_some_and(|t| t.is_ref());
    let by = if borrowed {
        format!("*{}", receiver(by))
    } else {
        written(by).into_owned()
    };
    out.add(
        "clippy::manual_div_ceil",
        "manually reimplementing `div_ceil`",
        o.span.clone(),
    )
    .replace(MACHINE, format!("{text}.div_ceil({by})"));
}
