//! Statement and expression checks. Only direct children can supply the relevant operators or punctuation.

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use super::{Change, Passes, SourceMatch};
use crate::{attribute::trivia, clippy::binary};

pub(super) fn check<'a>(node: SyntaxNode<'a>, run: &Passes) -> Option<SourceMatch<'a>> {
    match node.kind() {
        N::Statement if run.placeholder => placeholder(node),
        N::Binary if run.assignments => assignments(node),
        N::Expression if run.alternatives && node.text().starts_with(b"if") => branch(node),
        N::Aggregate | N::Postfix if run.parentheses && node.text().ends_with(b")") => parentheses(node),
        _ => None,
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

fn assignments(node: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let [_, op, mut rhs] = binary(node)?;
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

fn branch(node: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let mut children = node.child_nodes();
    let then = children.find(|n| n.kind() == N::Block)?;
    let next = children.next()?;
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
    let gap = str::from_utf8(&node.source()[from..next.range().start]).ok()?;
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
