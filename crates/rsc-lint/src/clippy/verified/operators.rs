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
        "arithmetic_side_effects",
        Check::Body(&[Form::Binary, Form::Prefix, Form::Method], arithmetic::risky),
    ),
    Row(
        "float_arithmetic",
        Check::Body(&[Form::Binary, Form::Prefix], arithmetic::floating_point),
    ),
    Row(
        "eq_op float_cmp_const",
        Check::Body(&[Form::Macro], comparisons::asserted),
    ),
    Row(
        "absurd_extreme_comparisons assign_op_pattern bad_bit_mask cmp_owned decimal_bitwise_operands \
         double_comparisons duration_subsec eq_op erasing_op float_cmp float_cmp_const float_equality_without_abs \
         identity_op impossible_comparisons ineffective_bit_mask integer_division integer_division_remainder_used \
         invalid_upcast_comparisons manual_div_ceil manual_is_multiple_of manual_isolate_lowest_one manual_midpoint \
         misrefactored_assign_op modulo_arithmetic modulo_one needless_bitwise_bool new_instead_of_clear op_ref \
         redundant_comparisons self_assignment verbose_bit_mask",
        Check::Body(&[Form::Binary], check),
    ),
    Row(
        "precedence precedence_bits",
        Check::Node(&[Form::Binary, Form::Method], precedence),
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

// An operand whose operator binds tighter than a bit operator beside it, and a call behind a closure without a block.
fn precedence<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(receiver) = n.method_receiver() {
        if receiver.kind() == N::Expression && word(receiver, "|") {
            let around = vec![(start_of(receiver), "(".to_owned()), (end_of(receiver), ")".to_owned())];
            out.add("clippy::precedence", "precedence might not be obvious", n.range())
                .parts(MACHINE, around);
        }
        return;
    }
    let Some([left, op, right]) = binary(n) else { return };
    let shifts = match src(op) {
        "&" | "|" | "^" => true,
        "<<" | ">>" => false,
        _ => return,
    };
    let competing = |operand: Node<'_>| match src(binary(operand)?[1]) {
        "+" | "-" | "*" | "/" | "%" => Some("clippy::precedence"),
        "<<" | ">>" if shifts => Some("clippy::precedence_bits"),
        _ => None,
    };
    let Some(rule) = [left, right].into_iter().filter_map(competing).min() else {
        return;
    };
    let enclosed = |operand| match competing(operand) {
        Some(_) => format!("({})", src(operand)),
        None => src(operand).to_owned(),
    };
    let gap = slice(n, left.range().end..right.range().start);
    let gap = if gap.contains('/') {
        gap.to_owned()
    } else {
        format!(" {} ", src(op))
    };
    out.add(rule, "operator precedence might not be obvious", n.range())
        .replace(MACHINE, format!("{}{gap}{}", enclosed(left), enclosed(right)));
}
