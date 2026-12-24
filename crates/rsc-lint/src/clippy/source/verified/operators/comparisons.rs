//! The rules on two operands: equal ones, needless references and copies, and floats.

use super::*;

/// The macros that compare their arguments.
const ASSERTIONS: [&str; 4] = ["assert_eq", "assert_ne", "debug_assert_eq", "debug_assert_ne"];

/// The pinned `eq_op`: `a == a`.
pub(super) fn same(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    if !matches!(o.sign, "+" | "*" | "%" | "<<" | ">>") && equal::typed(body, o.left, o.right) {
        let message = format!("equal expressions as operands to `{}`", o.sign);
        out.add("clippy::eq_op", message, o.span.clone());
    }
}

/// The pinned `eq_op` and `float_cmp_const` on an assertion: `assert_eq!(a, a)`.
pub(super) fn asserted(body: &Body<'_, '_, '_>, n: Node<'_>, out: &mut Output) {
    let Some(name) = called(n).filter(|name| ASSERTIONS.contains(name)) else {
        return;
    };
    let mut args = child(n, N::TokenTree).into_iter().flat_map(|g| g.child_nodes());
    let (Some(a), Some(b)) = (args.next(), args.next()) else {
        return;
    };
    if body.exports.types.is_some_and(|types| types.defines_macro(name)) {
        return;
    }
    if equal::typed(body, a, b) {
        let message = format!("identical args used in this `{name}!` macro call");
        out.add("clippy::eq_op", message, a.range().start..b.range().end);
    }
    if float(body, a).is_some() && [a, b].iter().any(|n| compared(body, *n) == Some(false)) {
        let arrays = [a, b].iter().any(|n| float(body, *n) == Some(true));
        let message = if arrays {
            "strict comparison of `f32` or `f64` constant arrays"
        } else {
            "strict comparison of `f32` or `f64` constant"
        };
        out.add("clippy::float_cmp_const", message, n.range());
    }
}

/// Whether an expression is an array of floats, or none when it is no float.
fn float(body: &Body<'_, '_, '_>, n: Node<'_>) -> Option<bool> {
    if body.typed.number(n).is_some_and(floating) {
        return Some(false);
    }
    let array =
        matches!(body.typed.ty(n)?.peeled(), Ty::Array(item, _) if matches!(**item, Ty::Std(t, _) if floating(t)));
    array.then_some(true)
}

/// Whether a comparison with a float is strict: a value that only the function decides gives `true`, and a constant of
/// another item `false`. A zero and an infinity have an exact value.
fn compared(body: &Body<'_, '_, '_>, n: Node<'_>) -> Option<bool> {
    fn exact(value: &Value) -> bool {
        match value {
            Value::Float(number) => *number == 0.0 || number.is_infinite(),
            Value::List(values) => values.iter().all(exact),
            _ => false,
        }
    }
    match body.typed.evaluated(n, None) {
        Some(value) if exact(&value) => None,
        Some(_) => Some(body.typed.fixed(n)),
        None => (!hidden(body, n)).then_some(true),
    }
}

/// The pinned `float_cmp` and `float_cmp_const`: `a == b` on floats.
pub(super) fn floats(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let sides = [o.left, o.right];
    let Some(array) = float(body, o.left).filter(|_| matches!(o.sign, "==" | "!=")) else {
        return;
    };
    let [Some(left), Some(right)] = sides.map(|n| compared(body, n)) else {
        return;
    };
    let sign = |n: Node<'_>| {
        let mut n = unwrapped(n);
        while let Some(("-", value)) = prefix(n) {
            n = unwrapped(value);
        }
        method(n, "signum").is_some()
    };
    let named = name(body.function).unwrap_or_default();
    if sides.into_iter().all(sign)
        || matches!(named, "eq" | "ne" | "is_nan")
        || named.starts_with("eq_")
        || named.ends_with("_eq")
    {
        return;
    }
    let array = array || float(body, o.right) == Some(true);
    let local = left && right;
    let message = match (local, array) {
        (true, false) => "strict comparison of `f32` or `f64`",
        (true, true) => "strict comparison of `f32` or `f64` arrays",
        (false, false) => "strict comparison of `f32` or `f64` constant",
        (false, true) => "strict comparison of `f32` or `f64` constant arrays",
    };
    let rule = if local {
        "clippy::float_cmp"
    } else {
        "clippy::float_cmp_const"
    };
    let hit = out.add(rule, message, o.span.clone());
    if !array {
        let sign = if o.sign == "==" { "<" } else { ">" };
        let difference = numbers::subtraction(o.left, o.right);
        hit.replace(PLACEHOLDERS, format!("({difference}).abs() {sign} error_margin"));
    }
}

/// The pinned `float_equality_without_abs`: `a - b < f32::EPSILON`.
pub(super) fn difference(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let (value, limit) = match o.sign {
        "<" => (o.left, o.right),
        ">" => (o.right, o.left),
        _ => return,
    };
    let epsilon = || {
        let owner = body.typed.qualifier(unwrapped(limit));
        matches!(defaults::words(unwrapped(limit))[..], [_, "EPSILON"]) && matches!(owner, Ty::Std(t, _) if floating(t))
    };
    if let Some((a, b)) = op(unwrapped(value), "-")
        && unwrapped(limit).kind() == N::Path
        && epsilon()
        && [a, b].into_iter().all(|n| body.typed.number(n).is_some_and(floating))
    {
        out.add(
            "clippy::float_equality_without_abs",
            "float equality check without `.abs()`",
            o.span.clone(),
        )
        .edit(value.range(), REVIEW, format!("({}).abs()", numbers::subtraction(a, b)));
    }
}

/// The pinned `double_comparisons`: `x == y || x < y`.
pub(super) fn doubled(body: &Body<'_, '_, '_>, o: &Operation<'_>, out: &mut Output) {
    let (Some([a, first, b]), Some([x, second, y])) = (binary(unwrapped(o.left)), binary(unwrapped(o.right))) else {
        return;
    };
    let sign = match (o.sign, src(first), src(second)) {
        ("||", "==", "<") | ("||", "<", "==") => "<=",
        ("||", "==", ">") | ("||", ">", "==") => ">=",
        ("||", "<", ">") | ("||", ">", "<") => "!=",
        ("&&", "<=", ">=") | ("&&", ">=", "<=") => "==",
        ("&&", "!=", ">=") | ("&&", ">=", "!=") => ">",
        ("&&", "!=", "<=") | ("&&", "<=", "!=") => "<",
        _ => return,
    };
    // The pinned rule also gives `a != b` for floats, where a NaN is neither less nor greater but not equal.
    let total = || operands(body, [a, b]).is_some_and(|sides| sides.iter().all(|t| ordered(body, t)));
    if (sign != "!=" || total()) && equal::typed(body, a, x) && equal::typed(body, b, y) {
        let text = format!("{} {sign} {}", src(a), src(b));
        let grouped = o.span != o.node.range();
        out.add(
            "clippy::double_comparisons",
            "this binary expression can be simplified",
            o.span.clone(),
        )
        .replace(MACHINE, if grouped { format!("({text})") } else { text });
    }
}

/// Whether each two values of a type that has `<` are equal, or one is less. Of the types of the library, only a float
/// and a type that holds one have another order.
fn ordered(body: &Body<'_, '_, '_>, ty: &Ty) -> bool {
    match ty {
        Ty::Ref(_, item) | Ty::Slice(item) | Ty::Array(item, _) => ordered(body, item),
        Ty::Std(name, _) if floating(name) => false,
        Ty::Std(_, parts) | Ty::Tuple(parts) => parts.iter().all(|t| ordered(body, t)),
        Ty::Local(..) => body.exports.types.is_some_and(|types| types.implements(ty, "cmp::Ord")),
        Ty::Param(name) => body.typed.bounded(name, "cmp::Ord"),
        Ty::Unknown => false,
    }
}

/// The type of an operand. A number whose type the code leaves open takes the type `other`, or the one that Rust gives
/// it.
fn known(body: &Body<'_, '_, '_>, n: Node<'_>, other: Option<&'static str>) -> Option<Ty> {
    fn filled(ty: Ty, name: &'static str) -> Ty {
        match ty {
            Ty::Ref(mutable, inner) => Ty::Ref(mutable, Box::new(filled(*inner, name))),
            _ => Ty::Std(name, Vec::new()),
        }
    }
    let ty = body.typed.ty(n);
    if ty.as_ref().is_some_and(certain) {
        return ty;
    }
    let name = match body.typed.number(n)? {
        "{integer}" => other.unwrap_or("i32"),
        "{float}" => other.unwrap_or("f64"),
        name => name,
    };
    Some(filled(ty.unwrap_or(Ty::Unknown), name))
}

/// The types of both operands.
pub(super) fn operands(body: &Body<'_, '_, '_>, [a, b]: [Node<'_>; 2]) -> Option<[Ty; 2]> {
    let name = |n| body.typed.number(n).and_then(closed);
    Some([known(body, a, name(b))?, known(body, b, name(a))?])
}

/// The pinned `op_ref`: `&a == &b`, where the operator also takes the values.
pub(super) fn borrowed<'a>(body: &Body<'_, '_, 'a>, o: &Operation<'a>, out: &mut Output) {
    let sides = [o.left, o.right];
    let literal = |n: &Node<'_>| unwrapped(*n).kind() == N::Literal;
    let target = |n| {
        prefix(unwrapped(n))
            .filter(|(o, _)| matches!(*o, "&" | "&mut"))
            .map(|(_, v)| v)
    };
    let targets = sides.map(target);
    let (Some(path), Some(types)) = (operation(o.sign), body.exports.types) else {
        return;
    };
    if targets.iter().all(Option::is_none) || sides.iter().any(literal) {
        return;
    }
    let [x, y] = [0, 1].map(|i| targets[i].unwrap_or(sides[i]));
    let (Some([value, other]), Some([left, right])) = (operands(body, [x, y]), operands(body, sides)) else {
        return;
    };
    // The operator of a type can be the one that its implementation needs.
    let around = ancestors(body.root, body.function).pop();
    let header = around
        .filter(|i| types.of_trait(body.exports.file, *i, path))
        .and_then(|i| types.header(body.exports.file, i));
    let is = |a: &Ty, b: &Ty| matches!((a, b), (Ty::Local(f, s, _), Ty::Local(g, t, _)) if (f, s) == (g, t));
    if header.is_some_and(|(a, b)| is(&value, &a) && is(&other, &b) || is(&value, &b) && is(&other, &a)) {
        return;
    }
    let compares = path.starts_with("cmp::");
    let fits = |a: &Ty, b: &Ty| types.operates(a, path, b) == Some(true);
    let copies = [&value, &other].map(|t| body.typed.copy(t));
    let (message, kept) = match (targets, copies) {
        ([Some(_), Some(_)], _) if (compares || copies == [true, true]) && fits(&value, &other) => {
            ("needlessly taken reference of both operands", [false, false])
        }
        ([Some(_), Some(_)], [true, false]) if fits(&value, &right) => {
            ("needlessly taken reference of left operand", [false, true])
        }
        ([Some(_), Some(_)], [false, true]) if fits(&left, &other) => {
            ("needlessly taken reference of right operand", [true, false])
        }
        ([Some(_), None], [copy, _]) if (compares || copy) && fits(&value, &right) => {
            ("needlessly taken reference of left operand", [false, true])
        }
        ([None, Some(_)], [_, copy]) if (compares || copy) && fits(&left, &other) => {
            ("taken reference of right operand", [true, false])
        }
        _ => return,
    };
    let hit = out.add("clippy::op_ref", message, o.span.clone());
    let edit = |i: usize, n: Node<'a>| (sides[i].range(), src(n).to_owned());
    match kept {
        [false, false] => hit.parts(MACHINE, vec![edit(0, x), edit(1, y)]),
        [false, _] => hit.edit(sides[0].range(), MACHINE, src(x)),
        _ => hit.edit(sides[1].range(), MACHINE, src(y)),
    }
}

/// The argument of a call that gives an owned value: `x.to_string()`, `x.to_owned()` or `String::from(x)`.
fn created<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>) -> Option<Node<'a>> {
    if matches!(method_name(n), Some("to_string" | "to_owned")) {
        let receiver = n.method_receiver().filter(|_| arg(n).is_none())?;
        let ty = body.typed.ty(receiver)?;
        return body
            .typed
            .inherent(&ty, method_name(n).unwrap_or_default())
            .is_none()
            .then_some(receiver);
    }
    let (path, value) = (first(n).filter(|p| p.kind() == N::Path)?, arg(n)?);
    let created = n.kind() == N::Postfix && src(n).ends_with(')') && n.child_nodes().nth(2).is_none() && {
        let ty = body.typed.ty(n);
        match leaf(path)? {
            "from" => ty.is_some_and(|t| certain(&t) && !body.typed.copy(&t)) && library(body, path),
            "from_str" => library(body, path),
            _ => false,
        }
    };
    created.then_some(value)
}

/// Whether the last name of a path names a function of a trait of the library, and not one of the type before it.
fn library<'a>(body: &Body<'_, '_, 'a>, path: Node<'a>) -> bool {
    let name = leaf(path).unwrap_or_default();
    match body.typed.qualifier(path) {
        Ty::Std(owner, _) => !(owner == "str" && name == "from_str"),
        ty @ Ty::Local(..) => body
            .exports
            .types
            .is_some_and(|types| types.associated(&ty, name).is_empty()),
        _ => false,
    }
}

/// The pinned `cmp_owned`: `x.to_string() == y`, where the value itself compares with `y`.
pub(super) fn owned<'a>(body: &Body<'_, '_, 'a>, o: &Operation<'a>, out: &mut Output) {
    let compares = operation(o.sign).is_some_and(|path| path.starts_with("cmp::"));
    let Some(types) = body.exports.types.filter(|_| compares) else {
        return;
    };
    for (call, other, left) in [(o.left, o.right, true), (o.right, o.left, false)] {
        let Some(value) = created(body, unwrapped(call)) else {
            continue;
        };
        let Some([ty, to]) = operands(body, [value, other]) else {
            continue;
        };
        let fits = |a: &Ty, b: &Ty| types.operates(a, "cmp::PartialEq", b) == Some(true);
        let implemented = |ty: &Ty| (fits(ty, &to), fits(&to, ty));
        let under = match &ty {
            Ty::Ref(_, inner) => implemented(inner),
            _ => (false, false),
        };
        let (text, (own, turned)) = match implemented(&ty) {
            (false, false) => (format!("*{}", src(value)), under),
            found => (src(value).to_owned(), found),
        };
        if !own && !turned {
            continue;
        }
        let message = "this creates an owned instance just for comparison";
        let whole = call.range().start.min(other.range().start)..call.range().end.max(other.range().end);
        if prefix(unwrapped(other)).is_some_and(|(o, _)| o == "*") {
            out.add("clippy::cmp_owned", message, whole);
            continue;
        }
        let hit = out.add("clippy::cmp_owned", message, call.range());
        if own && left || turned && !left {
            hit.edit(call.range(), MACHINE, text);
            continue;
        }
        let between = o.left.range().end..o.right.range().start;
        let sides = if own { [&text, src(other)] } else { [src(other), &text] };
        hit.edit(
            whole,
            MACHINE,
            format!("{}{}{}", sides[0], slice(o.node, between), sides[1]),
        );
    }
}
