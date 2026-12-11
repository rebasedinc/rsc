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

/// Rustfmt retains an assignment when rewriting its operands would lose a comment beside the operator.
pub(super) fn commented_assignment(node: SyntaxNode<'_>) -> bool {
    node.children()
        .any(|c| matches!(c, Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _)))
        && matches!(
            operator(node),
            Some(b"=" | b"+=" | b"-=" | b"*=" | b"/=" | b"%=" | b"&=" | b"|=" | b"^=" | b"<<=" | b">>=")
        )
}

pub(super) fn breakable(op: &[u8], in_const_block: bool) -> bool {
    matches!(op, b"&&" | b"||" | b"==" | b"!=" | b"<" | b"<=" | b">" | b">=")
        || in_const_block && matches!(op, b"+" | b"-" | b"*" | b"/" | b"%")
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
            return true;
        }
        let Some(width) = chains::operand_width(right) else {
            return false;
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
