//! The pinned rules for the operands of integer arithmetic: `needless_nonzero_get` and `panicking_overflow_checks`.

use super::*;
use rsc_analysis::{Ty, Typed};

/// The unsigned integer types.
const UNSIGNED: [&str; 6] = ["u8", "u16", "u32", "u64", "u128", "usize"];

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let mut types = Inferred::new(exports);
    for f in nodes(root, N::Item).filter(|f| function(*f)) {
        let Some(body) = child(f, N::Block) else { continue };
        for n in body.descendants_pruned(|k| k == N::Item) {
            if overflows(f, n, &mut types) {
                out.add(
                    "clippy::panicking_overflow_checks",
                    "you are trying to use classic C overflow conditions that will fail in Rust",
                    references::spanned(body, n),
                );
            }
            nonzero(root, f, n, &mut types, out);
        }
    }
}

// `a + b < a` and `a < a - b` of unsigned integers, also with the sides in the other order.
fn overflows(f: Node<'_>, n: Node<'_>, types: &mut Inferred<'_>) -> bool {
    let (less, more) = match binary(n).map(|[a, o, b]| (src(o), unwrapped(a), unwrapped(b))) {
        Some(("<", a, b)) => (a, b),
        Some((">", a, b)) => (b, a),
        _ => return false,
    };
    let (a, b, other, sum) = match (op(less, "+"), op(more, "-")) {
        (Some((a, b)), _) => (a, b, more, true),
        (None, Some((a, b))) => (a, b, less, false),
        _ => return false,
    };
    if !(equal::value(a, other) || sum && equal::value(b, other)) {
        return false;
    }
    let Some(typed) = types.of(f) else { return false };
    // A literal without a suffix takes the type of the other operand.
    let mut stated = [a, b, other]
        .into_iter()
        .filter(|e| !numbers::unsuffixed(*e))
        .map(|e| integer_of(typed, e));
    match stated.next() {
        Some(Some(first)) => UNSIGNED.contains(&first) && stated.all(|t| t == Some(first)),
        _ => false,
    }
}

// The primitive type of an expression.
fn integer_of(typed: &Typed<'_, '_>, e: Node<'_>) -> Option<&'static str> {
    match typed.ty(e)? {
        Ty::Std(name, args) if args.is_empty() => Some(name),
        _ => None,
    }
}

// A `get` of a `NonZero` before a method or an operator that `NonZero` has with the same result.
fn nonzero(root: Node<'_>, f: Node<'_>, n: Node<'_>, types: &mut Inferred<'_>, out: &mut Output) {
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
    let Some(typed) = types.of(f) else { return };
    let Some(ty) = typed.ty(x) else { return };
    let Some(integer) = nonzero_integer(&ty) else { return };
    if only.is_some_and(|unsigned| UNSIGNED.contains(&integer) != unsigned)
        || left.is_some_and(|a| {
            // The operators of `NonZero` take no reference.
            !matches!(ty, Ty::Std("NonZero", _))
                || !numbers::unsuffixed(a) && integer_of(typed, a) != Some(integer)
                || minimum::in_constant(root, n.range().start)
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
