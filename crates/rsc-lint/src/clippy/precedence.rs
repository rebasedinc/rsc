//! Make the existing grouping explicit. Only direct operands can compete with a bitwise operator.

use std::ops::Range;

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use super::binary;

const PRECEDENCE: &str = "clippy::precedence";

/// One diagnostic on the full expression. Construct its suggestion only after policy selection.
#[derive(Debug)]
pub struct PrecedenceMatch<'a> {
    /// Qualified Clippy name.
    pub rule: &'static str,
    /// Primary diagnostic text.
    pub message: &'static str,
    change: Change<'a>,
}

#[derive(Debug)]
enum Change<'a> {
    Closure(Range<usize>),
    Binary {
        parts: [SyntaxNode<'a>; 3],
        wrap_left: bool,
        wrap_right: bool,
    },
}

impl PrecedenceMatch<'_> {
    /// Compare one replacement or two simultaneous insertions. Never drop comments around the operator.
    pub fn edits(self) -> impl Iterator<Item = (Range<usize>, String)> {
        let (first, second) = match self.change {
            Change::Closure(r) => (
                Some((r.start..r.start, "(".to_owned())),
                Some((r.end..r.end, ")".to_owned())),
            ),
            Change::Binary {
                parts,
                wrap_left,
                wrap_right,
            } => (replacement(parts, wrap_left, wrap_right), None),
        };
        first.into_iter().chain(second)
    }
}

fn replacement(
    [left, op, right]: [SyntaxNode<'_>; 3],
    wrap_left: bool,
    wrap_right: bool,
) -> Option<(Range<usize>, String)> {
    let range = left.range().start..right.range().end;
    let mut text = String::with_capacity(range.len() + 6);
    let operand = |out: &mut String, node: SyntaxNode<'_>, wrap| {
        if wrap {
            out.push('(');
        }
        out.push_str(str::from_utf8(node.text()).ok()?);
        if wrap {
            out.push(')');
        }
        Some(())
    };
    operand(&mut text, left, wrap_left)?;
    let gap = &op.source()[left.range().end..right.range().start];
    if gap.contains(&b'/') {
        text.push_str(str::from_utf8(gap).ok()?);
    } else {
        text.push(' ');
        text.push_str(str::from_utf8(op.text()).ok()?);
        text.push(' ');
    }
    operand(&mut text, right, wrap_right)?;
    Some((range, text))
}

/// Check an active authored expression. Skip expanded expressions and unresolved syntax.
pub fn precedence(node: SyntaxNode<'_>) -> Option<PrecedenceMatch<'_>> {
    if node.kind() == N::Postfix && node.text().ends_with(b")") {
        let member = node.child_nodes().next()?;
        if member.kind() != N::Postfix {
            return None;
        }
        let mut children = member.child_nodes();
        let receiver = children.next()?;
        let op = children.next()?;
        // A call inside an untyped closure belongs to the body, not to the receiver.
        if op.kind() == N::Operator
            && op.text() == b"."
            && receiver.kind() == N::Expression
            && receiver
                .children()
                .any(|e| matches!(e, Element::Token(Kind::Punct(b'|'), _)))
        {
            return Some(PrecedenceMatch {
                rule: PRECEDENCE,
                message: "precedence might not be obvious",
                change: Change::Closure(receiver.range()),
            });
        }
    }
    if node.kind() != N::Binary {
        return None;
    }
    let parts @ [left, op, right] = binary(node)?;
    let include_shifts = match op.text() {
        b"&" | b"|" | b"^" => true,
        b"<<" | b">>" => false,
        _ => return None,
    };
    let competing = |operand: SyntaxNode<'_>| {
        if operand.kind() != N::Binary {
            return None;
        }
        match binary(operand)?[1].text() {
            b"+" | b"-" | b"*" | b"/" | b"%" => Some(PRECEDENCE),
            b"<<" | b">>" if include_shifts => Some("clippy::precedence_bits"),
            _ => None,
        }
    };
    let left = competing(left);
    let right = competing(right);
    let rule = if left == Some(PRECEDENCE) || right == Some(PRECEDENCE) {
        PRECEDENCE
    } else {
        left.or(right)?
    };
    Some(PrecedenceMatch {
        rule,
        message: "operator precedence might not be obvious",
        change: Change::Binary {
            parts,
            wrap_left: left.is_some(),
            wrap_right: right.is_some(),
        },
    })
}
