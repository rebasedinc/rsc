//! Compare spaces and line breaks between parsed expressions. Never infer an operator from a comment.

use std::{borrow::Cow, ops::Range};

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use super::binary;

/// A formatting ambiguity warrants a diagnostic. Only the author can choose the intended operation.
#[derive(Debug)]
pub struct FormattingMatch {
    /// Qualified Clippy name.
    pub rule: &'static str,
    /// Original gap or insertion point.
    pub range: Range<usize>,
    /// Primary diagnostic text.
    pub message: Cow<'static, str>,
    /// The driver level and its advice. The advice requires a choice by the author.
    pub advice: (&'static str, Cow<'static, str>),
}

/// Visit each active node once. Use only authored expressions with their original tokens and syntax context.
pub fn formatting(node: SyntaxNode<'_>, mut emit: impl FnMut(FormattingMatch)) {
    let hit = match node.kind() {
        N::Block => return adjacent(node, &mut emit),
        N::Aggregate if node.text().starts_with(b"[") => return array(node, &mut emit),
        N::Binary => binary(node).and_then(operators),
        N::Expression if is_if(node) => alternatives(node).and_then(branch),
        _ => None,
    };
    if let Some(hit) = hit {
        emit(hit);
    }
}

pub(super) fn operators([left, op, right]: [SyntaxNode<'_>; 3]) -> Option<FormattingMatch> {
    if right.kind() != N::Prefix || op.range().end != right.range().start {
        return None;
    }
    let mut children = right.child_nodes();
    let prefix = children.next()?;
    let operand = children.next()?;
    let unary = match prefix.text() {
        b"-" => "-",
        b"!" => "!",
        b"*" => "*",
        _ => return None,
    };
    let range = left.range().end..operand.range().start;
    let binary = str::from_utf8(op.text()).ok()?;
    let (rule, message, advice) = if binary == "=" {
        (
            "clippy::suspicious_assignment_formatting",
            format!(
                "this looks like you are trying to use `.. {unary}= ..`, but you really are doing `.. = ({unary} ..)`"
            ),
            (
                "note",
                format!("to remove this lint, use either `{unary}=` or `= {unary}`").into(),
            ),
        )
    } else {
        if binary.ends_with('=') && !matches!(binary, "==" | "!=" | "<=" | ">=")
            || !op.source()[prefix.range().end..range.end].ends_with(b" ")
        {
            return None;
        }
        (
            "clippy::suspicious_unary_op_formatting",
            format!(
                "by not having a space between `{binary}` and `{unary}` it looks like `{binary}{unary}` is a single operator"
            ),
            (
                "help",
                format!("put a space between `{binary}` and `{unary}` and remove the space after `{unary}`").into(),
            ),
        )
    };
    Some(FormattingMatch {
        rule,
        advice,
        range,
        message: message.into(),
    })
}

fn is_if(node: SyntaxNode<'_>) -> bool {
    node.kind() == N::Expression && node.text().starts_with(b"if")
}

pub(super) fn alternatives(node: SyntaxNode<'_>) -> Option<[SyntaxNode<'_>; 2]> {
    let mut children = node.child_nodes();
    let then = children.find(|n| n.kind() == N::Block)?;
    Some([then, children.next()?])
}

pub(super) fn branch([then, next]: [SyntaxNode<'_>; 2]) -> Option<FormattingMatch> {
    let range = then.range().end..next.range().start;
    let gap = str::from_utf8(&then.source()[range.clone()]).ok()?;
    let (before, after) = gap.split_once("else")?;
    if !after.contains('\n') || gap.contains('/') {
        return None;
    }
    let (message, note) = if is_if(next) {
        (
            "this is an `else if` but the formatting might hide it",
            "to remove this lint, remove the `else` or remove the new line between `else` and `if`",
        )
    } else {
        // Allow a line break on each side of else when both branches use separate brace lines.
        if next.kind() != N::Block || before.matches('\n').count() == 1 && after.matches('\n').count() == 1 {
            return None;
        }
        (
            "this is an `else {..}` but the formatting might hide it",
            "to remove this lint, remove the `else` or remove the new line between `else` and `{..}`",
        )
    };
    Some(FormattingMatch {
        rule: "clippy::suspicious_else_formatting",
        advice: ("note", note.into()),
        range,
        message: message.into(),
    })
}

fn adjacent(block: SyntaxNode<'_>, emit: &mut impl FnMut(FormattingMatch)) {
    let mut previous = None;
    for stmt in block.child_nodes() {
        let end = previous.take();
        let Some(expr) = stmt
            .child_nodes()
            .next()
            .filter(|e| stmt.kind() == N::Statement && stmt.range().start == e.range().start)
        else {
            continue;
        };
        let conditional = is_if(expr);
        if let Some(start) = end
            && (conditional || expr.kind() == N::Block)
        {
            let range = start..expr.range().start;
            let gap = &block.source()[range.clone()];
            if !gap.contains(&b'\n') && str::from_utf8(gap).is_ok_and(|s| s.chars().all(char::is_whitespace)) {
                let (message, note) = if conditional {
                    (
                        "this looks like an `else if` but the `else` is missing",
                        "to remove this lint, add the missing `else` or add a new line before the second `if`",
                    )
                } else {
                    (
                        "this looks like an `else {..}` but the `else` is missing",
                        "to remove this lint, add the missing `else` or add a new line before the next block",
                    )
                };
                emit(FormattingMatch {
                    rule: "clippy::possible_missing_else",
                    advice: ("note", note.into()),
                    range,
                    message: message.into(),
                });
            }
        }
        if conditional && stmt.range().end == expr.range().end {
            previous = Some(expr.range().end);
        }
    }
}

fn column(node: SyntaxNode<'_>) -> usize {
    let before = &node.source()[..node.range().start];
    let line = before.rsplit(|&b| b == b'\n').next().unwrap_or_default();
    str::from_utf8(line).map_or(0, |text| text.chars().count())
}

fn array(node: SyntaxNode<'_>, emit: &mut impl FnMut(FormattingMatch)) {
    // A repeat expression has no element list. Ignore semicolons inside nested expressions.
    if node
        .children()
        .any(|c| matches!(c, Element::Token(Kind::Punct(b';'), _)))
    {
        return;
    }
    for element in node.child_nodes().filter(|e| e.kind() == N::Binary) {
        if let Some([left, op, _]) = binary(element)
            && matches!(op.text(), b"-" | b"*" | b"&&")
            && node.source()[left.range().end..op.range().start].contains(&b'\n')
            && column(op) <= column(left)
        {
            let at = left.range().end;
            emit(FormattingMatch {
                rule: "clippy::possible_missing_comma",
                advice: (
                    "note",
                    "to remove this lint, add a comma or write the expr in a single line".into(),
                ),
                range: at..at,
                message: "possibly missing a comma here".into(),
            });
        }
    }
}
