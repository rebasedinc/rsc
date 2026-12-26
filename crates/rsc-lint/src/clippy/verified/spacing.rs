//! The pinned rules on spaces and line breaks that can hide what an expression does. Only the author can choose the
//! intended operation, so no rule proposes an edit.

use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        "suspicious_assignment_formatting suspicious_unary_op_formatting",
        Check::Node(&[Form::Binary], operator),
    ),
    Row("suspicious_else_formatting", Check::Node(&[Form::If], alternative)),
    Row("possible_missing_else", Check::Node(&[Form::Block], adjacent)),
    Row("possible_missing_comma", Check::Node(&[Form::Aggregate], array)),
];

// `a =- b` and `a &&! b`.
fn operator<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some([left, op, right]) = binary(n).filter(|[_, op, r]| op.range().end == r.range().start) else {
        return;
    };
    let Some((prefix, operand)) = first(right).zip(arg(right)).filter(|_| right.kind() == N::Prefix) else {
        return;
    };
    let (op, unary) = (src(op), src(prefix));
    let span = left.range().end..operand.range().start;
    let assigns = op.ends_with('=') && !matches!(op, "==" | "!=" | "<=" | ">=");
    if !matches!(unary, "-" | "!" | "*") {
        return;
    }
    if op == "=" {
        let message = format!(
            "this looks like you are trying to use `.. {unary}= ..`, but you really are doing `.. = ({unary} ..)`"
        );
        out.add("clippy::suspicious_assignment_formatting", message, span);
    } else if !assigns && slice(n, prefix.range().end..span.end).ends_with(' ') {
        let message = format!(
            "by not having a space between `{op}` and `{unary}` it looks like `{op}{unary}` is a single operator"
        );
        out.add("clippy::suspicious_unary_op_formatting", message, span);
    }
}

// An `else` with a line break behind it.
fn alternative<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some((_, then, Some(next))) = branches(n) else {
        return;
    };
    let span = then.range().end..next.range().start;
    let gap = slice(n, span.clone());
    let Some((before, after)) = gap.split_once("else").filter(|_| !gap.contains('/')) else {
        return;
    };
    let lines = |text: &str| text.matches('\n').count();
    let chained = form(next) == Form::If;
    // Each branch can have its own brace lines.
    if lines(after) == 0 || !chained && (next.kind() != N::Block || lines(before) == 1 && lines(after) == 1) {
        return;
    }
    let what = if chained { "else if" } else { "else {..}" };
    let message = format!("this is an `{what}` but the formatting might hide it");
    out.add("clippy::suspicious_else_formatting", message, span);
}

// An `if` or a block on the line where the `if` in front of it ends.
fn adjacent<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let mut previous = None;
    for statement in n.child_nodes() {
        let end = previous.take();
        let value = first(statement).filter(|v| v.range().start == statement.range().start);
        let Some(value) = value.filter(|_| statement.kind() == N::Statement) else {
            continue;
        };
        let conditional = form(value) == Form::If;
        if let Some(end) = end.filter(|_| conditional || value.kind() == N::Block) {
            let span = end..value.range().start;
            let gap = slice(n, span.clone());
            if !gap.contains('\n') && gap.trim().is_empty() {
                let what = if conditional { "else if" } else { "else {..}" };
                let message = format!("this looks like an `{what}` but the `else` is missing");
                out.add("clippy::possible_missing_else", message, span);
            }
        }
        if conditional && statement.range().end == value.range().end {
            previous = Some(value.range().end);
        }
    }
}

// An element that starts a line with an operator, in front of the operand on the line above.
fn array<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if !src(n).starts_with('[') || word(n, ";") {
        return;
    }
    let column = |at: usize| {
        let before = slice(n, 0..at);
        before.rsplit('\n').next().unwrap_or_default().chars().count()
    };
    for [left, op, _] in n.child_nodes().filter(|e| e.kind() == N::Binary).filter_map(binary) {
        let (end, start) = (left.range().end, op.range().start);
        if matches!(src(op), "-" | "*" | "&&")
            && slice(n, end..start).contains('\n')
            && column(start) <= column(left.range().start)
        {
            let message = "possibly missing a comma here";
            out.add("clippy::possible_missing_comma", message, end..end);
        }
    }
}
