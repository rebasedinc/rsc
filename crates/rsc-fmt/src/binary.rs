//! Select line breaks between Boolean operands and comparisons.

use rsc_syntax::{Element, NodeKind, SyntaxNode};

use crate::chains;

fn operands(node: SyntaxNode<'_>) -> Option<(SyntaxNode<'_>, SyntaxNode<'_>, SyntaxNode<'_>)> {
    if node.kind() != NodeKind::Binary {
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

pub(super) fn comparison_or_boolean(op: &[u8]) -> bool {
    matches!(op, b"&&" | b"||" | b"==" | b"!=" | b"<" | b"<=" | b">" | b">=")
}

/// Count the remaining operands from the right. Each operator consumes part of the available line.
pub(super) fn wraps(mut group: SyntaxNode<'_>, first: usize, mut room: usize) -> bool {
    while let Some((left, op, right)) = operands(group) {
        if op.range().start < first {
            break;
        }
        if right.kind() == NodeKind::Postfix && chains::Shape::read(right).is_some_and(|chain| chain.wraps(0)) {
            return true;
        }
        let Some(width) = chains::operand_width(right) else {
            return false;
        };
        let Some(remaining) = room.checked_sub(op.text().len() + 2 + width) else {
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
