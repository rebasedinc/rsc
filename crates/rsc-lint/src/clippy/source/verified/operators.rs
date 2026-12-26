//! The pinned `operators` pass: the rules on a binary operator, an assignment and a negation, in the order of that pass.
//! A rule stays silent when the types of the function do not show a fact that it needs.

use super::body::Body;
use super::comparisons::dereferenced;
use super::references::{layers, prefix};
use super::*;
use rsc_analysis::{INTEGERS, Ty, Value, operation};

mod arithmetic;
mod assignments;
mod comparisons;
mod constants;
mod identity;

/// A binary expression.
struct Operation<'a> {
    node: Node<'a>,
    left: Node<'a>,
    sign: &'a str,
    right: Node<'a>,
}

pub(super) const ROWS: &[Row] = &[
    Row(
        &["clippy::arithmetic_side_effects"],
        Check::Body(&[Form::Binary, Form::Prefix, Form::Method], arithmetic::risky),
    ),
    Row(
        &["clippy::float_arithmetic"],
        Check::Body(&[Form::Binary, Form::Prefix], arithmetic::floating_point),
    ),
    Row(
        &["clippy::eq_op", "clippy::float_cmp_const"],
        Check::Body(&[Form::Macro], comparisons::asserted),
    ),
    Row(
        &[
            "clippy::absurd_extreme_comparisons",
            "clippy::assign_op_pattern",
            "clippy::bad_bit_mask",
            "clippy::cmp_owned",
            "clippy::decimal_bitwise_operands",
            "clippy::double_comparisons",
            "clippy::duration_subsec",
            "clippy::eq_op",
            "clippy::erasing_op",
            "clippy::float_cmp",
            "clippy::float_cmp_const",
            "clippy::float_equality_without_abs",
            "clippy::identity_op",
            "clippy::impossible_comparisons",
            "clippy::ineffective_bit_mask",
            "clippy::integer_division",
            "clippy::integer_division_remainder_used",
            "clippy::invalid_upcast_comparisons",
            "clippy::manual_div_ceil",
            "clippy::manual_is_multiple_of",
            "clippy::manual_isolate_lowest_one",
            "clippy::manual_midpoint",
            "clippy::misrefactored_assign_op",
            "clippy::modulo_arithmetic",
            "clippy::modulo_one",
            "clippy::needless_bitwise_bool",
            "clippy::new_instead_of_clear",
            "clippy::op_ref",
            "clippy::redundant_comparisons",
            "clippy::self_assignment",
            "clippy::verbose_bit_mask",
        ],
        Check::Body(&[Form::Binary], check),
    ),
];

fn check<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some([left, operator, right]) = binary(n) else {
        return;
    };
    let o = Operation {
        node: n,
        left,
        sign: src(operator),
        right,
    };
    if o.sign == "=" {
        return assignments::assigned(body, &o, out);
    }
    if equal::assigns(operator) {
        return assignments::compound(body, &o, out);
    }
    if o.sign == "as" {
        return;
    }
    constants::extreme(body, &o, out);
    // The operator of `!m!(1)` comes from the source, and its operand from the macro.
    let expanded = |n| prefix(unwrapped(n)).is_some_and(|(o, v)| !o.starts_with('&') && called(unwrapped(v)).is_some());
    if !expanded(left) && !expanded(right) {
        comparisons::same(body, &o, out);
        comparisons::borrowed(body, &o, out);
    }
    constants::erased(body, &o, out);
    identity::check(body, &o, out);
    constants::upcast(body, &o, out);
    arithmetic::lazy(body, &o, out);
    arithmetic::midpoint(body, &o, out);
    arithmetic::multiple(body, &o, out);
    arithmetic::lowest(body, &o, out);
    arithmetic::decimal(body, &o, out);
    constants::masked(body, &o, out);
    constants::verbose(body, &o, out);
    comparisons::doubled(body, &o, out);
    constants::paired(body, &o, out);
    arithmetic::subsecond(body, &o, out);
    comparisons::difference(body, &o, out);
    arithmetic::divided(body, &o, out);
    comparisons::owned(body, &o, out);
    comparisons::floats(body, &o, out);
    arithmetic::remainder(body, &o, out);
    arithmetic::rounded(body, &o, out);
}

/// The types of two numbers, also behind references.
fn numbers(body: &Body<'_>, [a, b]: [Node<'_>; 2]) -> Option<[&'static str; 2]> {
    Some([body.typed.number(a)?, body.typed.number(b)?])
}

fn integral(ty: &str) -> bool {
    INTEGERS.contains(&ty)
}

fn floating(ty: &str) -> bool {
    ty.starts_with('f')
}

/// The operator of the same comparison with its sides exchanged.
fn turned(sign: &str) -> &str {
    match sign {
        "<" => ">",
        ">" => "<",
        "<=" => ">=",
        ">=" => "<=",
        sign => sign,
    }
}

/// Whether a number can be a constant whose value is unknown here: it names no local and no constant parameter, and it
/// holds no call and no cast.
fn hidden(body: &Body<'_>, n: Node<'_>) -> bool {
    let read = |c: Node<'_>| match c.kind() {
        N::Path => {
            let local = src(c) == "self" || body.typed.locals().at(c.range().start).is_some();
            !local && !body.typed.parameter(c)
        }
        N::Binary => binary(c).is_none_or(|[_, o, _]| src(o) != "as"),
        N::Postfix => !src(c).ends_with([')', '?']),
        N::Expression => false,
        _ => true,
    };
    body.typed.number(n).is_some() && n.descendants().all(read) && body.typed.evaluated(n).is_none()
}
