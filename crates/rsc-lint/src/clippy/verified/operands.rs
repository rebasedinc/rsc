//! The pinned rules for the operands of integer arithmetic and of comparisons side by side.

use super::*;
use rsc_analysis::{Ty, Typed};

/// The unsigned integer types.
const UNSIGNED: [&str; 6] = ["u8", "u16", "u32", "u64", "u128", "usize"];

pub(super) const ROWS: &[Row] = &[
    Row("panicking_overflow_checks", Check::Body(&[Form::Binary], overflows)),
    Row(
        "needless_nonzero_get",
        Check::Body(&[Form::Binary, Form::Method], nonzero),
    ),
    Row("int_plus_one", Check::Node(&[Form::Binary], offset)),
    Row(
        "suspicious_operation_groupings",
        Check::Node(&[Form::Binary], groupings),
    ),
];

// `a + b < a` and `a < a - b` of unsigned integers, also with the sides in the other order.
fn overflows<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let (less, more) = match binary(n).map(|[a, o, b]| (src(o), unwrapped(a), unwrapped(b))) {
        Some(("<", a, b)) => (a, b),
        Some((">", a, b)) => (b, a),
        _ => return,
    };
    let (a, b, other, sum) = match (op(less, "+"), op(more, "-")) {
        (Some((a, b)), _) => (a, b, more, true),
        (None, Some((a, b))) => (a, b, less, false),
        _ => return,
    };
    if !(equal::value(a, other) || sum && equal::value(b, other)) {
        return;
    }
    // A literal without a suffix takes the type of the other operand.
    let mut stated = [a, b, other]
        .into_iter()
        .filter(|e| !numbers::unsuffixed(*e))
        .map(|e| integer_of(body.typed, e));
    if let Some(Some(first)) = stated.next()
        && UNSIGNED.contains(&first)
        && stated.all(|t| t == Some(first))
    {
        out.add(
            "clippy::panicking_overflow_checks",
            "you are trying to use classic C overflow conditions that will fail in Rust",
            body.span(n),
        );
    }
}

// The primitive type of an expression.
fn integer_of(typed: &Typed<'_>, e: Node<'_>) -> Option<&'static str> {
    match typed.ty(e)? {
        Ty::Std(name, args) if args.is_empty() => Some(name),
        _ => None,
    }
}

// A `get` of a `NonZero` before a method or an operator that `NonZero` has with the same result.
fn nonzero<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let (operation, left, get) = if let Some([a, o, b]) = binary(n) {
        (src(o), Some(a), unwrapped(b))
    } else if let (Some(name), Some(x), None) = (method_name(n), n.method_receiver(), arg(n)) {
        (name, None, unwrapped(x))
    } else {
        return;
    };
    // The minor number of the Rust version that has the operation. The operators do not work in a `const` context.
    let (since, only) = match operation {
        "/" | "%" => (51, Some(true)),
        "/=" | "%=" => (79, Some(true)),
        "leading_zeros" | "trailing_zeros" => (53, None),
        "is_power_of_two" => (59, Some(true)),
        "ilog2" | "ilog10" => (67, Some(true)),
        "is_positive" | "is_negative" => (71, Some(false)),
        _ => return,
    };
    let (Some(x), Some(name)) = (method(get, "get"), first(get)) else {
        return;
    };
    let typed = body.typed;
    let Some(ty) = typed.ty(x) else { return };
    let Some(integer) = nonzero_integer(&ty) else { return };
    // The receiver and the call must have the same expansion context.
    if called(x).is_some()
        || only.is_some_and(|unsigned| UNSIGNED.contains(&integer) != unsigned)
        || left.is_some_and(|a| {
            // The operators of `NonZero` take no reference.
            !matches!(ty, Ty::Std("NonZero", _))
                || !numbers::unsuffixed(a) && integer_of(typed, a) != Some(integer)
                || body.krate.types.in_constant(body.file, n.range().start) != Some(false)
        })
    {
        return;
    }
    out.add(
        "clippy::needless_nonzero_get",
        format!("unnecessary `get` before `{operation}`"),
        name.range().end - "get".len()..get.range().end,
    )
    .since(since)
    .edit(x.range().end..get.range().end, MACHINE, "");
}

// The integer type of a `NonZero`, also behind a reference or a standard owner.
fn nonzero_integer(ty: &Ty) -> Option<&'static str> {
    let mut at = ty;
    loop {
        at = match at {
            Ty::Ref(_, target) => target,
            Ty::Std("Box" | "Rc" | "Arc", args) => args.first()?,
            Ty::Std("NonZero", args) => {
                return match args.as_slice() {
                    [Ty::Std(name, _)] => Some(name),
                    _ => None,
                };
            }
            _ => return None,
        };
    }
}

// `a >= b + 1` and `a - 1 >= b` are `a > b`.
fn offset<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let (less, more) = match binary(n).map(|[a, o, b]| (src(o), a, b)) {
        Some(("<=", a, b)) => (a, b),
        Some((">=", a, b)) => (b, a),
        _ => return,
    };
    let one = |e: Node<'_>| rsc_analysis::integer(src(e)).is_some_and(|(value, ty)| value == 1 && !ty.starts_with('f'));
    let shifted = match (binary(less), binary(more)) {
        (Some([a, sign, b]), _) if src(sign) == "+" && (one(a) || one(b)) => true,
        (_, Some([_, sign, b])) => src(sign) == "-" && one(b),
        _ => false,
    };
    if shifted {
        let message = "unnecessary `>= y + 1` or `x - 1 >=`";
        out.add("clippy::int_plus_one", message, n.range());
    }
}

// The two fields that a comparison or an operation reads.
fn read(term: Node<'_>) -> Option<[Span; 2]> {
    let field = |e: Node<'_>| match e.children().last()? {
        Element::Token(Kind::Ident | Kind::RawIdent, r) if e.kind() == N::Postfix => Some(r),
        _ => None,
    };
    let known = ["==", "!=", "<", ">", "<=", ">=", "+", "-", "*", "/"];
    let [a, _, b] = binary(term).filter(|[_, op, _]| known.contains(&src(*op)))?;
    Some([field(a)?, field(b)?])
}

// Two terms side by side of which one reads the same field two times, as `a.x == b.x && a.y == b.x`. Only the author
// knows which fields belong together.
fn groupings<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let linked = |[_, op, _]: &[Node<'_>; 3]| matches!(src(*op), "&&" | "||" | "+" | "-" | "*" | "/");
    let Some([left, op, right]) = binary(n).filter(linked) else {
        return;
    };
    // In a chain, the expression on the left has the term in front of this one.
    let chain = binary(left).filter(|[_, link, _]| src(*link) == src(op));
    let (left, right) = (bare(chain.map_or(left, |[_, _, last]| last)), bare(right));
    let (Some(a), Some(b)) = (read(left), read(right)) else {
        return;
    };
    let text = |r: &Span| slice(n, r.clone());
    let same = |[a, b]: &[Span; 2]| text(a) == text(b);
    let (field, term, [x, y]) = match (same(&a), same(&b)) {
        (true, false) => (text(&a[0]), right, b),
        (false, true) if chain.is_none() => (text(&b[0]), left, a),
        _ => return,
    };
    let (old, new) = if text(&x) == field { (x, y) } else { (y, x) };
    let start = term.range().start;
    let mut fixed = src(term).to_owned();
    fixed.replace_range(old.start - start..old.end - start, text(&new));
    out.add(
        "clippy::suspicious_operation_groupings",
        "this sequence of operators looks suspiciously like a bug",
        term.range(),
    )
    .replace(REVIEW, fixed);
}
