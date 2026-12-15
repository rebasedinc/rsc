//! Select line breaks between operands in conditions, ranges, and const expressions.

use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

use crate::chains;

fn operands(node: SyntaxNode<'_>) -> Option<(SyntaxNode<'_>, SyntaxNode<'_>, SyntaxNode<'_>)> {
    if !matches!(node.kind(), NodeKind::Binary | NodeKind::LetChain | NodeKind::Range) {
        return None;
    }
    let mut nodes = node.children().filter_map(|c| match c {
        Element::Node(n) => Some(n),
        Element::Token(_, _) => None,
    });
    let (left, op, right) = (nodes.next()?, nodes.next()?, nodes.next()?);
    (op.kind() == NodeKind::Operator && nodes.next().is_none()).then_some((left, op, right))
}

pub(super) fn operator(node: SyntaxNode<'_>) -> Option<&[u8]> {
    operands(node).map(|(_, op, _)| op.text())
}

/// A guard must leave the pattern when its condition needs a break even on an empty line.
pub(super) fn multiline_guard(condition: SyntaxNode<'_>) -> bool {
    condition.children().any(|child| {
        matches!(child, Element::Node(n) if n.kind() == NodeKind::LetChain
            && operands(n).is_some_and(|(_, op, _)| wraps(n, op.range().start, 100)))
    }) || multiline_literal(condition)
}

fn multiline_literal(node: SyntaxNode<'_>) -> bool {
    node.text().contains(&b'\n')
        && node.tokens().any(|(kind, r)| {
            let base = node.range().start;
            matches!(kind, Kind::Literal(_)) && node.text()[r.start - base..r.end - base].contains(&b'\n')
        })
}

/// A comparison or a single boolean operator can break once without moving the binding.
pub(super) fn single_break(node: SyntaxNode<'_>) -> bool {
    operands(node).is_some_and(|(left, op, _)| {
        !arithmetic_or_bitwise(op.text()) && !(matches!(op.text(), b"&&" | b"||") && operator(left) == Some(op.text()))
    })
}

pub(super) fn right_operand(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    operands(node).map(|(_, _, right)| right)
}

/// Prefixes and parentheses stay on the same line as the name before a binary operator.
pub(super) fn wrapped_left_width(node: SyntaxNode<'_>) -> Option<usize> {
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
    chains::operand_width(left)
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

pub(super) fn flat_value(node: SyntaxNode<'_>) -> bool {
    operands(node).is_some_and(|(left, op, right)| {
        (node.kind() == NodeKind::Range || op.text() == b"as" || breakable(op.text()))
            && ![left, right]
                .iter()
                .any(|&n| chains::Shape::read(n).is_some_and(|s| s.wraps(0)))
    })
}

pub(super) fn has_wide_record(node: SyntaxNode<'_>) -> bool {
    operands(node).is_some_and(|(_, _, right)| crate::layout::record_open(right).is_some())
}

pub(super) fn breakable(op: &[u8]) -> bool {
    matches!(op, b"&&" | b"||" | b"==" | b"!=" | b"<" | b"<=" | b">" | b">=") || arithmetic_or_bitwise(op)
}

/// Only matches with arms need separate lines for their bodies.
pub(super) fn multiline_match(node: SyntaxNode<'_>) -> bool {
    chains::is_match(node)
        && node
            .children()
            .any(|c| matches!(c, Element::Node(n) if n.kind() == NodeKind::Pattern))
}

/// Count the remaining operands from the right. Each operator consumes part of the available line.
pub(super) fn wraps(mut group: SyntaxNode<'_>, first: usize, mut room: usize) -> bool {
    while let Some((left, op, right)) = operands(group) {
        if op.range().start < first {
            break;
        }
        if group.kind() == NodeKind::LetChain && !(right.kind() == NodeKind::Let && chains::simple_condition(left)) {
            return true;
        }
        let shape = (right.kind() == NodeKind::Postfix)
            .then(|| chains::Shape::read(right))
            .flatten();
        if multiline_match(right) || shape.as_ref().is_some_and(|chain| chain.wraps(0)) {
            return !arithmetic_or_bitwise(op.text())
                || chains::operand_width(left).is_none_or(|w| w + 2 + op.text().len() > 4);
        }
        let Some(width) = shape.and_then(|chain| chain.closure_width()).or_else(|| {
            // A binding or negation hides the call. Count the closure without optional braces on both passes.
            if (right.kind() == NodeKind::Let || right.kind() == NodeKind::Prefix && right.text().starts_with(b"!"))
                && right.text().contains(&b'|')
            {
                chains::guard_width(right)
            } else if chains::is_if(right) {
                crate::layout::short_if_width(right).map(usize::from)
            } else {
                chains::operand_width(right)
            }
        }) else {
            // A bare block can stay beside the operator.
            return chains::is_if(right)
                || matches!(op.text(), b"&&" | b"||")
                    && (matches!(right.kind(), NodeKind::Postfix | NodeKind::Aggregate)
                        && (right.text().contains(&b'{') || multiline_literal(right))
                        || op.range().start != first && crate::macro_args::call_group(right).is_some())
                || crate::layout::record_open(right).is_some()
                    && chains::operand_width(left).is_some_and(|width| width > 4);
        };
        let spaces = if group.kind() == NodeKind::Range { 0 } else { 2 };
        let Some(remaining) = room.checked_sub(op.text().len() + spaces + width) else {
            // A prefix no wider than one indent can stay with the first operand of a multiline right side.
            if op.range().start == first
                && arithmetic_or_bitwise(op.text())
                && right.kind() == NodeKind::Binary
                && !right.text().starts_with(b"(")
                && chains::operand_width(left).is_some_and(|w| w + spaces + op.text().len() <= 4)
                && let Some((head, inner, _)) = operands(right)
                && breakable(inner.text())
                && chains::operand_width(head).is_some_and(|w| spaces + op.text().len() + w <= room)
            {
                return false;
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
