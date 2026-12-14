//! Statement and expression checks. Only direct children can supply the relevant operators or punctuation.

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use super::{Change, Passes, SourceMatch};
use crate::{
    attribute::trivia,
    clippy::{FormattingMatch, PrecedenceMatch, binary, formatting, precedence},
};

pub(super) fn visit<'a>(node: SyntaxNode<'a>, run: &Passes, mut emit: impl FnMut(SourceMatch<'a>)) {
    let layout = |m: FormattingMatch| {
        let mut hit = SourceMatch::new(m.rule, m.range, m.message);
        hit.advice = Some(m.advice);
        hit
    };
    let order = |m: PrecedenceMatch<'a>| {
        let mut hit = SourceMatch::new(m.rule, node.range(), m.message);
        hit.change = Change::Precedence(m);
        hit
    };
    let hit = match node.kind() {
        N::Statement if run.placeholder => placeholder(node),
        N::Binary if run.precedence || run.operators || run.assignments => {
            let Some(parts) = binary(node) else { return };
            if run.precedence
                && let Some(m) = precedence::operators(parts)
            {
                emit(order(m));
            }
            if run.operators
                && let Some(m) = formatting::operators(parts)
            {
                emit(layout(m));
            }
            if !run.assignments {
                return;
            }
            assignments(node, parts)
        }
        N::Expression if (run.branches || run.alternatives) && node.text().starts_with(b"if") => {
            let Some(parts) = formatting::alternatives(node) else {
                return;
            };
            // The missing final branch precedes a layout warning. An empty block follows it.
            let mut alternative = if run.alternatives { branch(parts) } else { None };
            if parts[1].kind() == N::Expression
                && let Some(hit) = alternative.take()
            {
                emit(hit);
            }
            if run.branches
                && let Some(m) = formatting::branch(parts)
            {
                emit(layout(m));
            }
            alternative
        }
        N::Block if run.adjacent => return formatting(node, |m| emit(layout(m))),
        N::Aggregate if run.arrays && node.text().starts_with(b"[") => return formatting(node, |m| emit(layout(m))),
        N::Aggregate | N::Postfix if run.parentheses && node.text().ends_with(b")") => parentheses(node),
        _ => None,
    };
    if node.kind() == N::Postfix
        && run.precedence
        && let Some(m) = precedence(node)
    {
        emit(order(m));
    }
    if let Some(hit) = hit {
        emit(hit);
    }
}

fn placeholder(stmt: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let source = stmt.source();
    let mut parts = stmt.children().filter(|e| match e {
        Element::Token(k, _) => !trivia(*k),
        Element::Node(n) => n.kind() != N::Attribute,
    });
    let Element::Token(_, start) = parts.next()? else {
        return None;
    };
    if &source[start.clone()] != b"let" {
        return None;
    }
    let Element::Node(pattern) = parts.next()? else {
        return None;
    };
    let Element::Token(Kind::Punct(b':'), colon) = parts.next()? else {
        return None;
    };
    let Element::Node(ty) = parts.next()? else { return None };
    if ty.kind() != N::Type || ty.text() != b"_" {
        return None;
    }
    let mut hit = SourceMatch::new(
        "clippy::let_with_type_underscore",
        start.start..stmt.range().end,
        "variable declared with type underscore",
    );
    let from = pattern.range().end;
    let prefix = str::from_utf8(&source[from..colon.start]).ok()?;
    let remove = from + prefix.trim_end().len()..ty.range().end;
    if !source[remove.clone()].contains(&b'/') {
        hit = hit.advice("remove the explicit type `_` declaration");
        hit.change = Change::Remove(remove);
    }
    Some(hit)
}

// A trailing comma changes parentheses into a tuple. Never unwrap a tuple or a call's argument list.
fn enclosed(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if node.kind() != N::Aggregate || !node.text().starts_with(b"(") {
        return None;
    }
    let mut nodes = node.child_nodes();
    let inner = nodes.next()?;
    if nodes.next().is_some()
        || node
            .children()
            .any(|e| matches!(e, Element::Token(Kind::Punct(b','), _)))
    {
        return None;
    }
    Some(inner)
}

fn assignments<'a>(node: SyntaxNode<'a>, [_, op, mut rhs]: [SyntaxNode<'a>; 3]) -> Option<SourceMatch<'a>> {
    if op.text() != b"=" {
        return None;
    }
    while let Some(inner) = enclosed(rhs) {
        rhs = inner;
    }
    if rhs.kind() != N::Binary || binary(rhs)?[1].text() != b"=" {
        return None;
    }
    Some(SourceMatch::new(
        "clippy::multi_assignments",
        node.range(),
        "assignments don't nest intuitively",
    ))
}

fn branch([then, next]: [SyntaxNode<'_>; 2]) -> Option<SourceMatch<'_>> {
    if next.kind() == N::Expression && next.text().starts_with(b"if") {
        let mut nested = next.child_nodes();
        nested.find(|n| n.kind() == N::Block)?;
        return nested.next().is_none().then(|| {
            SourceMatch::new(
                "clippy::else_if_without_else",
                next.range(),
                "`if` expression with an `else if`, but without a final `else`",
            )
            .advice("add an `else` block here")
        });
    }
    if next.kind() != N::Block || next.child_nodes().next().is_some() {
        return None;
    }
    let from = then.range().end;
    let gap = str::from_utf8(&then.source()[from..next.range().start]).ok()?;
    let body = str::from_utf8(next.text()).ok()?.strip_prefix('{')?.strip_suffix('}')?;
    if gap.trim() != "else" || !body.trim().is_empty() {
        return None;
    }
    let mut hit = SourceMatch::new(
        "clippy::needless_else",
        from + gap.len() - gap.trim_start().len()..next.range().end,
        "this `else` branch is empty",
    );
    hit = hit.advice("you can remove it");
    hit.change = Change::Replace("");
    Some(hit)
}

fn parentheses(node: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let call = node.kind() == N::Postfix;
    let group = if call {
        let mut args = node.child_nodes();
        let callee = args.next()?;
        let arg = args.next()?;
        if args.next().is_some() || !surrounds(node, callee.range().end, arg) {
            return None;
        }
        arg
    } else {
        node
    };
    let inner = enclosed(group)?;
    let nested = inner.kind() == N::Aggregate && inner.text().starts_with(b"(");
    // A nested group has its own visit. Never count it again at the call.
    if nested == call {
        return None;
    }
    let mut hit = SourceMatch::new("clippy::double_parens", group.range(), "unnecessary parentheses");
    if surrounds(group, group.range().start, inner) {
        hit = hit.advice("remove them");
        hit.change = Change::Replace(str::from_utf8(inner.text()).ok()?);
    } else if !call {
        return None;
    }
    Some(hit)
}

fn surrounds(outer: SyntaxNode<'_>, start: usize, inner: SyntaxNode<'_>) -> bool {
    let source = outer.source();
    source[start..inner.range().start].trim_ascii() == b"("
        && source[inner.range().end..outer.range().end].trim_ascii() == b")"
}
