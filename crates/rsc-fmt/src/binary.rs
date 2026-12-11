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

pub(super) fn assignment(op: &[u8]) -> bool {
    matches!(
        op,
        b"=" | b"+=" | b"-=" | b"*=" | b"/=" | b"%=" | b"&=" | b"|=" | b"^=" | b"<<=" | b">>="
    )
}

/// Rustfmt retains an assignment when rewriting its operands would lose a comment beside the operator.
pub(super) fn commented_assignment(node: SyntaxNode<'_>) -> bool {
    node.children()
        .any(|c| matches!(c, Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _)))
        && operator(node).is_some_and(assignment)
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
        arithmetic_or_bitwise(op.text())
            || (op.text() == b"as" || breakable(op.text()))
                && ![left, right]
                    .iter()
                    .any(|&n| chains::Shape::read(n).is_some_and(|s| s.wraps(0)))
    })
}

fn wide_record(mut value: SyntaxNode<'_>) -> bool {
    while value.kind() == NodeKind::Prefix {
        let Some(Element::Node(inner)) = value.children().last() else {
            return false;
        };
        value = inner;
    }
    value.kind() == NodeKind::Aggregate
        && value
            .children()
            .any(|c| matches!(c, Element::Token(Kind::Punct(b'{'), r) if crate::layout::wide_fields(value, r.end)))
}

pub(super) fn has_wide_record(node: SyntaxNode<'_>) -> bool {
    operands(node).is_some_and(|(_, _, right)| wide_record(right))
}

pub(super) fn breakable(op: &[u8]) -> bool {
    matches!(op, b"&&" | b"||" | b"==" | b"!=" | b"<" | b"<=" | b">" | b">=") || arithmetic_or_bitwise(op)
}

/// Count the remaining operands from the right. Each operator consumes part of the available line.
pub(super) fn wraps(mut group: SyntaxNode<'_>, first: usize, mut room: usize) -> bool {
    while let Some((left, op, right)) = operands(group) {
        if op.range().start < first {
            break;
        }
        if group.kind() == NodeKind::LetChain
            && !(right.kind() == NodeKind::Let
                && (matches!(left.text(), b"true" | b"false")
                    || left.kind() == NodeKind::Path
                        && left
                            .tokens()
                            .next()
                            .is_some_and(|(k, r)| matches!(k, Kind::Ident | Kind::RawIdent) && r == left.range())))
        {
            return true;
        }
        if right.kind() == NodeKind::Postfix && chains::Shape::read(right).is_some_and(|chain| chain.wraps(0)) {
            return !arithmetic_or_bitwise(op.text())
                || chains::operand_width(left).is_none_or(|w| w + 2 + op.text().len() > 4);
        }
        let Some(width) = chains::operand_width(right) else {
            return wide_record(right) && chains::operand_width(left).is_some_and(|width| width > 4);
        };
        let spaces = if group.kind() == NodeKind::Range { 0 } else { 2 };
        let Some(remaining) = room.checked_sub(op.text().len() + spaces + width) else {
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
