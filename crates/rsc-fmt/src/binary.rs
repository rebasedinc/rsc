//! Select line breaks between operands in conditions, ranges, and const expressions.

use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

use crate::chains;

fn operands(node: SyntaxNode<'_>) -> Option<(SyntaxNode<'_>, SyntaxNode<'_>, SyntaxNode<'_>)> {
    if !matches!(node.kind(), NodeKind::Binary | NodeKind::LetChain | NodeKind::Range) {
        return None;
    }
    let mut nodes = node.child_nodes();
    let (left, op, right) = (nodes.next()?, nodes.next()?, nodes.next()?);
    (op.kind() == NodeKind::Operator && nodes.next().is_none()).then_some((left, op, right))
}

pub(super) fn operator(node: SyntaxNode<'_>) -> Option<&[u8]> {
    operands(node).map(|(_, op, _)| op.text())
}

/// A guard must leave the pattern when its condition needs a break even on an empty line.
pub(super) fn multiline_guard(lim: crate::Limits, condition: SyntaxNode<'_>) -> bool {
    condition.children().any(|child| {
        matches!(child, Element::Node(n) if n.kind() == NodeKind::LetChain
            && operands(n).is_some_and(|(_, op, _)| wraps(lim, n, op.range().start, lim.max)))
    }) || multiline_literal(condition)
}

fn multiline_literal(node: SyntaxNode<'_>) -> bool {
    node.text().contains(&b'\n')
        && node.tokens().any(|(kind, r)| {
            let base = node.range().start;
            matches!(kind, Kind::Literal(_)) && node.text()[r.start - base..r.end - base].contains(&b'\n')
        })
}

/// Braces around this expression would turn its first operand into a statement.
pub(super) fn starts_with_block(mut value: SyntaxNode<'_>) -> bool {
    if value.kind() != NodeKind::Binary {
        return false;
    }
    while let Some((left, _, _)) = operands(value) {
        value = left;
    }
    matches!(value.kind(), NodeKind::Block | NodeKind::Expression) && value.text().ends_with(b"}")
}

/// A comparison or a single boolean operator can break once without moving the binding.
pub(super) fn single_break(node: SyntaxNode<'_>) -> bool {
    operands(node).is_some_and(|(left, op, _)| {
        !arithmetic_or_bitwise(op.text()) && !(matches!(op.text(), b"&&" | b"||") && operator(left) == Some(op.text()))
    })
}

/// A cast can move its type below a call when the left operand alone fits on the first line.
pub(super) fn cast_operand(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let (left, op, _) = operands(node)?;
    (op.text() == b"as").then_some(left)
}

pub(super) fn right_operand(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    operands(node).map(|(_, _, right)| right)
}

/// Prefixes and parentheses stay on the same line as the name before a binary operator.
pub(super) fn wrapped_left_width(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<usize> {
    let (left, op, _) = operands(node)?;
    if !breakable(op.text()) {
        return None;
    }
    let mut value = left;
    while value.kind() != NodeKind::Path {
        if value.kind() == NodeKind::Prefix {
            let Element::Node(inner) = value.children().last()? else {
                return None;
            };
            value = inner;
        } else {
            value = chains::grouped_operand(value)?;
        }
    }
    if value.range() == left.range() {
        return None;
    }
    chains::operand_width(lim, left)
}

pub(super) fn assignment(op: &[u8]) -> bool {
    matches!(
        op,
        b"=" | b"+=" | b"-=" | b"*=" | b"/=" | b"%=" | b"&=" | b"|=" | b"^=" | b"<<=" | b">>="
    )
}

/// A comment beside an operator protects the sequence of operands that use that operator.
/// A comment inside a call belongs to the call.
pub(super) fn commented_operator(mut node: SyntaxNode<'_>) -> bool {
    if !node.text().contains(&b'/') {
        return false;
    }
    while let Some((left, op, _)) = operands(node) {
        if node
            .children()
            .any(|c| matches!(c, Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _)))
        {
            return true;
        }
        if !matches!(left.kind(), NodeKind::Binary | NodeKind::LetChain) || operator(left) != Some(op.text()) {
            break;
        }
        node = left;
    }
    false
}

pub(super) fn arithmetic_or_bitwise(op: &[u8]) -> bool {
    matches!(
        op,
        b"+" | b"-" | b"*" | b"/" | b"%" | b"&" | b"|" | b"^" | b"<<" | b">>"
    )
}

pub(super) fn left_value_broke(node: SyntaxNode<'_>, at: usize) -> bool {
    operands(node)
        .is_some_and(|(left, _, _)| left.range().contains(&at) && operator(left).is_some_and(arithmetic_or_bitwise))
}

pub(super) fn flat_value(lim: crate::Limits, node: SyntaxNode<'_>) -> bool {
    operands(node).is_some_and(|(mut left, op, right)| {
        // A repeated operator shares one list of operands. Its first chain still has to fit.
        while let Some((start, inner, _)) = operands(left)
            && inner.text() == op.text()
        {
            left = start;
        }
        (node.kind() == NodeKind::Range || op.text() == b"as" || breakable(op.text()))
            && ![left, right]
                .iter()
                .any(|&n| chains::Shape::read(lim, chains::chain_operand(n)).is_some_and(|s| s.wraps(lim, 0)))
    })
}

pub(super) fn range_wraps(lim: crate::Limits, node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Range
        && operands(node)
            .is_some_and(|(left, _, right)| chains::range_call_wraps(lim, left) || chains::range_call_wraps(lim, right))
}

pub(super) fn has_wide_record(lim: crate::Limits, node: SyntaxNode<'_>) -> bool {
    operands(node).is_some_and(|(_, _, right)| crate::layout::record_open(lim, right).is_some())
}

pub(super) fn breakable(op: &[u8]) -> bool {
    matches!(op, b"&&" | b"||" | b"==" | b"!=" | b"<" | b"<=" | b">" | b">=") || arithmetic_or_bitwise(op)
}

/// Only matches with arms need separate lines for their bodies.
pub(super) fn multiline_match(node: SyntaxNode<'_>) -> bool {
    chains::is_match(node) && node.child_nodes().any(|n| n.kind() == NodeKind::Pattern)
}

/// Count the remaining operands from the right. Each operator consumes part of the available line.
pub(super) fn wraps(lim: crate::Limits, mut group: SyntaxNode<'_>, first: usize, mut room: usize) -> bool {
    while let Some((left, op, right)) = operands(group) {
        if op.range().start < first {
            break;
        }
        if group.kind() == NodeKind::LetChain && !(right.kind() == NodeKind::Let && chains::simple_condition(left)) {
            return true;
        }
        if group.kind() == NodeKind::Range
            && right.kind() == NodeKind::Postfix
            && (chains::range_call_wraps(lim, right)
                || chains::operand_width(lim, right).is_some_and(|w| w + op.text().len() > room))
            && !chains::method_call(right)
        {
            return left.range().len() > 4;
        }
        let operand = chains::chain_operand(right);
        let shape = (operand.kind() == NodeKind::Postfix)
            .then(|| chains::Shape::read(lim, operand))
            .flatten();
        if multiline_match(right)
            || shape.as_ref().is_some_and(|chain| chain.wraps(lim, 0))
            || operand.kind() == NodeKind::Postfix && chains::multiline_call(lim, operand)
            || crate::macro_args::Shape::call(lim, operand).is_some_and(|(_, args)| args.wraps_arguments)
            || matches!(op.text(), b"==" | b"!=")
                && chains::sole_argument(operand)
                    .and_then(|a0| crate::layout::record_open(lim, a0))
                    .is_some()
        {
            if group.kind() == NodeKind::Range {
                return chains::operand_width(lim, left).is_none_or(|width| width + op.text().len() > 4);
            }
            return !arithmetic_or_bitwise(op.text())
                || chains::operand_width(lim, left).is_none_or(|w| w + 2 + op.text().len() > 4);
        }
        let Some(width) = shape
            .filter(|_| operand.range() == right.range())
            .and_then(|chain| chain.closure_width())
            .or_else(|| {
                // A binding or negation hides the call. Count the closure without optional braces on both passes.
                if matches!(op.text(), b"&&" | b"||") && right.text().contains(&b'{') {
                    chains::condition_width(lim, right)
                } else if (right.kind() == NodeKind::Let
                    || right.kind() == NodeKind::Prefix && right.text().starts_with(b"!"))
                    && right.text().contains(&b'|')
                {
                    chains::guard_width(lim, right)
                } else if chains::is_if(right) {
                    crate::layout::short_if_width(lim, right).map(usize::from)
                } else {
                    chains::operand_width(lim, right)
                }
            })
        else {
            // A bare block can stay beside the operator.
            return chains::is_if(right)
                || chains::grouped_operand(right).is_some()
                || matches!(op.text(), b"&&" | b"||")
                    && (matches!(operand.kind(), NodeKind::Postfix | NodeKind::Aggregate | NodeKind::Let)
                        && (operand.text().contains(&b'{') || multiline_literal(operand))
                        || crate::macro_args::call_group(operand)
                            .is_some_and(|g| op.range().start != first || g.text().contains(&b'\n')))
                || crate::layout::record_open(lim, right).is_some()
                    && chains::operand_width(lim, left).is_some_and(|width| width > 4)
                // A line comment gives the operand several rows. They stay beside a block opening or a prefix of
                // at most one indent (`rewrite_pairs_one_line`).
                || arithmetic_or_bitwise(op.text())
                    && !right.text().starts_with(b"{")
                    && right.tokens().any(|(kind, _)| matches!(kind, Kind::LineComment(_)))
                    && chains::operand_width(lim, left).is_none_or(|w| w + 2 + op.text().len() > 4);
        };
        let spaces = if group.kind() == NodeKind::Range { 0 } else { 2 };
        let Some(remaining) = room.checked_sub(op.text().len() + spaces + width) else {
            // A prefix no wider than one indent can stay with the first operand of a multiline right side.
            if op.range().start == first
                && arithmetic_or_bitwise(op.text())
                && chains::operand_width(lim, left).is_some_and(|w| w + spaces + op.text().len() <= 4)
            {
                let available = room.saturating_sub(spaces + op.text().len());
                if right.kind() == NodeKind::Postfix {
                    return chains::free_call_head(lim, right, available).is_none_or(|head| head > available);
                }
                if right.kind() == NodeKind::Binary
                    && !right.text().starts_with(b"(")
                    && let Some((head, inner, _)) = operands(right)
                    && breakable(inner.text())
                    && chains::operand_width(lim, head).is_some_and(|width| width <= available)
                {
                    return false;
                }
            }
            return true;
        };
        room = remaining;
        if op.range().start == first {
            break;
        }
        group = left;
    }
    false
}
