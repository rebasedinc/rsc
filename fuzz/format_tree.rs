//! Compares the grammatical structure of a candidate with the original tree.
//! The formatter guide lists the permitted spelling and list rewrites.

use rsc_syntax::{Base, Doc, Edition, Element, Kind, Literal, NodeKind, SyntaxNode, SyntaxTree};

#[derive(Eq, PartialEq)]
enum Event<'a> {
    Enter(NodeKind),
    Leave,
    Token(Kind, &'a [u8]),
    Imports(Vec<Vec<&'a [u8]>>),
    Crates(Vec<Vec<&'a [u8]>>),
}

pub(crate) fn equivalent(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>) -> bool {
    events(before) == events(after)
}

fn significant(node: SyntaxNode<'_>) -> impl Iterator<Item = Element<'_>> + Clone {
    node.children().filter(|e| {
        !matches!(
            e,
            Element::Token(
                Kind::Whitespace | Kind::Bom | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None),
                _
            )
        )
    })
}

/// Rust 2015 resolves a named import or restricted visibility from the crate root.
fn omit_root<'a>(tokens: &mut (impl Iterator<Item = Element<'a>> + Clone), edition: Edition) {
    if edition != Edition::E2015 {
        return;
    }
    let mut path = tokens.clone();
    if let (
        Some(Element::Token(Kind::Punct(b':'), first)),
        Some(Element::Token(Kind::Punct(b':'), second)),
        Some(Element::Token(Kind::Ident | Kind::RawIdent, _)),
    ) = (path.next(), path.next(), path.next())
        && first.end == second.start
    {
        tokens.nth(1);
    }
}

fn grouping(node: SyntaxNode<'_>) -> bool {
    if node.kind() != NodeKind::Aggregate {
        return false;
    }
    let mut children = significant(node);
    matches!(children.next(), Some(Element::Token(Kind::Punct(b'('), _)))
        && matches!(children.next(), Some(Element::Node(_)))
        && matches!(children.next(), Some(Element::Token(Kind::Punct(b')'), _)))
        && children.next().is_none()
}

fn match_expression(node: SyntaxNode<'_>, source: &[u8]) -> bool {
    node.kind() == NodeKind::Expression
        && matches!(significant(node).next(), Some(Element::Token(Kind::Keyword, r)) if &source[r.clone()] == b"match")
}

fn jump(expr: SyntaxNode<'_>) -> bool {
    expr.kind() == NodeKind::Expression
        && matches!(significant(expr).next(), Some(Element::Token(Kind::Keyword, word))
            if matches!(&expr.text()[word.start-expr.range().start..word.end-expr.range().start], b"return" | b"break" | b"continue"))
}

// Only a parenthesized invocation with one name or literal can gain an arm block.
// The macro check compares the exact argument and delimiter tokens.
fn macro_value(expr: SyntaxNode<'_>) -> bool {
    let mut parts = significant(expr);
    let (Some(Element::Node(path)), Some(Element::Token(Kind::Punct(b'!'), _)), Some(Element::Node(group)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let mut input = significant(group);
    path.kind() == NodeKind::Path
        && group.kind() == NodeKind::TokenTree
        && matches!(
            (input.next(), input.next(), input.next(), input.next()),
            (
                Some(Element::Token(Kind::Punct(b'('), _)),
                Some(Element::Token(Kind::Ident | Kind::Literal(_), _)),
                Some(Element::Token(Kind::Punct(b')'), _)),
                None
            )
        )
}

/// A match arm or untyped closure can omit a block around one tail expression.
fn tail_value<'a>(node: SyntaxNode<'a>, block: SyntaxNode<'a>, arm: bool) -> Option<SyntaxNode<'a>> {
    if block.kind() != NodeKind::Block
        || node.kind() != NodeKind::Expression
        || !arm
            && (!node
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _)))
                || node
                    .children()
                    .any(|c| matches!(c, Element::Node(n) if n.kind() == NodeKind::Type)))
    {
        return None;
    }
    let mut body = significant(block);
    let (
        Some(Element::Token(Kind::Punct(b'{'), _)),
        Some(Element::Node(stmt)),
        Some(Element::Token(Kind::Punct(b'}'), _)),
        None,
    ) = (body.next(), body.next(), body.next(), body.next())
    else {
        return None;
    };
    let mut children = significant(stmt);
    match (stmt.kind(), children.next(), children.next()) {
        (NodeKind::Statement, Some(Element::Node(expr)), None | Some(Element::Token(Kind::Punct(b';'), _)))
            if arm && jump(expr) && children.next().is_none() => Some(expr),
        (NodeKind::Statement, Some(Element::Node(expr)), None)
            if matches!(
                expr.kind(),
                NodeKind::Path
                    | NodeKind::Literal
                    | NodeKind::Postfix
                    | NodeKind::Aggregate
                    | NodeKind::Prefix
                    | NodeKind::Binary
            ) || !arm && matches!(expr.kind(), NodeKind::Range | NodeKind::Block)
                || expr.kind() == NodeKind::Expression
                && matches!(expr.children().next(), Some(Element::Token(Kind::Keyword, word))
                    if matches!(&expr.text()[..word.len()], b"match" | b"if")
                        || !arm && matches!(&expr.text()[..word.len()], b"unsafe" | b"while" | b"for" | b"loop"))
            || arm && expr.kind() == NodeKind::Expression && macro_value(expr)
            || !arm && expr.kind() == NodeKind::Expression && expr.children().any(|c| {
                matches!(c, Element::Token(Kind::Punct(b'|'), _))
                    || matches!(c, Element::Node(n) if n.kind() == NodeKind::TokenTree && n.text().starts_with(b"("))
            }) =>
        {
            Some(expr)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Previous {
    Other,
    Extern,
    ArmArrow,
    ArmBody,
    ClosureParameter,
}

fn events<'a>(tree: &'a SyntaxTree<'_>) -> Vec<Event<'a>> {
    let mut events = Vec::new();
    let root = tree.root();
    let mut stack = vec![(root, significant(root).peekable(), false, false, Previous::Other)];
    while let Some((node, children, parentheses, saw_comma, prior)) = stack.last_mut() {
        match children.next() {
            Some(Element::Node(inner)) => {
                let arm = *prior == Previous::ArmArrow;
                let mut inner = inner;
                while let Some(tail) = tail_value(*node, inner, arm) {
                    inner = tail;
                }
                *prior = if arm {
                    Previous::ArmBody
                } else if node.kind() == NodeKind::Expression && inner.kind() == NodeKind::Parameter {
                    Previous::ClosureParameter
                } else {
                    Previous::Other
                };
                // Empty item parameters and path arguments have no elements. Keep precise captures.
                if inner.kind() == NodeKind::Statement && inner.text() == b";"
                    || inner.kind() == NodeKind::Where && inner.text() == b"where"
                {
                    continue;
                }
                if inner.kind() == NodeKind::Generics
                    && matches!(node.kind(), NodeKind::Item | NodeKind::Path)
                    && inner.text().starts_with(b"<")
                    && inner.text().ends_with(b">")
                    && significant(inner).take(3).count() == 2
                {
                    match events.as_slice() {
                        [
                            ..,
                            Event::Token(Kind::Ident | Kind::RawIdent, _) | Event::Token(Kind::Keyword, b"impl"),
                        ] => continue,
                        [.., Event::Token(_, b":"), Event::Token(_, b":")] if node.kind() == NodeKind::Path => {
                            events.truncate(events.len() - 2);
                            continue;
                        }
                        _ => {}
                    }
                }
                if inner.kind() == NodeKind::Item
                    && inner.text().starts_with(b"extern")
                    && let Some(Element::Token(Kind::Keyword, r)) = significant(inner).nth(1)
                    && &tree.source()[r] == b"crate"
                    && !inner.text().contains(&b'/')
                {
                    let binding = inner
                        .tokens()
                        .filter_map(|(kind, r)| (kind != Kind::Whitespace).then_some(&tree.source()[r]))
                        .collect();
                    if let Some(Event::Crates(group)) = events.last_mut() {
                        group.push(binding);
                    } else {
                        events.push(Event::Crates(vec![binding]));
                    }
                    continue;
                }
                if inner.kind() == NodeKind::Item
                    && let Some(paths) = import_paths(inner, tree)
                {
                    if let Some(Event::Imports(group)) = events.last_mut() {
                        group.extend(paths);
                    } else {
                        events.push(Event::Imports(paths));
                    }
                    continue;
                }
                let transparent = grouping(inner)
                    || inner.kind() == NodeKind::Pattern
                        && inner.text().starts_with(b"|")
                        && match_expression(*node, tree.source())
                        && inner.child_nodes().count() == 1;
                if !transparent {
                    events.push(Event::Enter(inner.kind()));
                }
                if inner.kind() == NodeKind::Postfix {
                    // One physical decimal token can cover two successive field accesses.
                    for child in inner.children() {
                        if matches!(child, Element::Token(Kind::Literal(Literal::Float), r)
                            if tree.source()[r.clone()].contains(&b'.'))
                        {
                            events.push(Event::Enter(NodeKind::Postfix));
                        }
                    }
                }
                if inner.kind() == NodeKind::TokenTree {
                    // The macro comparator checks delimiters, leaves, literal spellings, and joint punctuation.
                    events.push(Event::Leave);
                } else {
                    let mut children = significant(inner).peekable();
                    if inner.kind() == NodeKind::Pattern && match_expression(*node, tree.source()) {
                        children.next_if(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _)));
                    } else if inner.kind() == NodeKind::Path && node.kind() == NodeKind::Visibility {
                        omit_root(&mut children, tree.edition());
                    }
                    stack.push((inner, children, transparent, false, Previous::Other));
                }
            }
            Some(Element::Token(kind, range)) => {
                let text = &tree.source()[range.clone()];
                // Rust lowers an empty trait binder and an omitted one to the same parameter list.
                if node.kind() == NodeKind::Where
                    && text == b"for"
                    && let Some(Element::Node(args)) = children.peek()
                    && args.kind() == NodeKind::Generics
                    && tree.source()[range.end..args.range().start].trim_ascii().is_empty()
                    && args.tokens().filter(|(kind, _)| *kind != Kind::Whitespace).count() == 2
                    && matches!(children.clone().nth(1), Some(Element::Node(path)) if path.kind() == NodeKind::Path)
                {
                    children.next();
                    continue;
                }
                if node.kind() == NodeKind::Postfix
                    && kind == Kind::Literal(Literal::Float)
                    && let Some(dot) = text.iter().position(|&b| b == b'.')
                {
                    let index = Kind::Literal(Literal::Integer(Base::Decimal));
                    events.push(Event::Token(index, &text[..dot]));
                    events.push(Event::Leave);
                    events.push(Event::Enter(NodeKind::Operator));
                    events.push(Event::Token(Kind::Punct(b'.'), &text[dot..=dot]));
                    events.push(Event::Leave);
                    if dot + 1 < text.len() {
                        events.push(Event::Token(index, &text[dot + 1..]));
                    }
                    *prior = Previous::Other;
                    continue;
                }
                if kind == Kind::Punct(b';')
                    && node.kind() == NodeKind::Statement
                    && children.peek().is_none()
                    && significant(*node).any(|child| matches!(child, Element::Node(expr) if jump(expr)))
                {
                    continue;
                }
                if *parentheses && matches!(kind, Kind::Punct(b'(' | b')')) {
                    continue;
                }
                if text == b"\"C\"" && *prior == Previous::Extern {
                    continue;
                }
                if kind == Kind::Punct(b',') {
                    let singleton = !*saw_comma
                        && matches!(node.kind(), NodeKind::Aggregate | NodeKind::Pattern | NodeKind::Type)
                        && node.text().starts_with(b"(");
                    *saw_comma = true;
                    let last = match children.peek() {
                        None => node.kind() == NodeKind::Where,
                        Some(Element::Token(Kind::Punct(b')' | b']' | b'>' | b'}'), _)) => true,
                        Some(Element::Token(Kind::Punct(b'|'), _)) => *prior == Previous::ClosureParameter,
                        _ => false,
                    };
                    if last && !singleton || *prior == Previous::ArmBody {
                        continue;
                    }
                }
                // Rustfmt removes trailing spaces from the shebang line.
                let text = if kind == Kind::Shebang {
                    text.trim_ascii_end()
                } else {
                    text
                };
                events.push(Event::Token(kind, text));
                *prior = if text == b"extern" {
                    Previous::Extern
                } else if text == b">" && match_expression(*node, tree.source()) {
                    Previous::ArmArrow
                } else {
                    Previous::Other
                };
            }
            None => {
                if !*parentheses && node.kind() != NodeKind::File {
                    events.push(Event::Leave);
                }
                stack.pop();
            }
        }
    }
    for event in &mut events {
        if let Event::Imports(paths) | Event::Crates(paths) = event {
            paths.sort_unstable();
        }
    }
    events
}

/// Expand grouped imports to bindings. Each binding keeps its attributes, visibility, absolute path, and alias.
fn import_paths<'a>(node: SyntaxNode<'a>, tree: &'a SyntaxTree<'_>) -> Option<Vec<Vec<&'a [u8]>>> {
    let source = tree.source();
    let mut tokens = significant(node);
    let mut head = tokens.next()?;
    let mut path = Vec::new();
    while let Element::Node(attr) = head
        && attr.kind() == NodeKind::Attribute
    {
        let mut punct_end = None;
        for (kind, r) in attr.tokens() {
            if matches!(
                kind,
                Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
            ) {
                continue;
            }
            let punct = matches!(kind, Kind::Punct(b) if !b"()[]{}_".contains(&b));
            if punct_end == Some(r.start) && (punct || matches!(kind, Kind::Lifetime | Kind::RawLifetime)) {
                path.push(&[][..]);
            }
            punct_end = punct.then_some(r.end);
            path.push(&source[r]);
        }
        head = tokens.next()?;
    }
    if let Element::Node(visibility) = head {
        if visibility.kind() != NodeKind::Visibility {
            return None;
        }
        path.push(visibility.text());
        head = tokens.next()?;
    }
    if !matches!(head, Element::Token(Kind::Keyword, span) if &source[span.clone()] == b"use") {
        return None;
    }
    omit_root(&mut tokens, tree.edition());
    let mut groups = vec![(path.len(), 0)];
    let mut paths = Vec::new();
    let mut leaf = false;
    for token in tokens {
        let Element::Token(kind, range) = token else {
            return None;
        };
        match kind {
            Kind::Punct(b'{') => {
                groups.push((path.len(), paths.len()));
                leaf = false;
            }
            Kind::Punct(b',' | b';' | b'}') => {
                let (prefix, count) = *groups.last()?;
                if leaf {
                    paths.push(path.clone());
                }
                if kind == Kind::Punct(b'}') {
                    if count == paths.len() {
                        path.push(b"{}");
                        paths.push(path.clone());
                    }
                    groups.pop();
                }
                path.truncate(groups.last().map_or(prefix, |g| g.0));
                leaf = false;
            }
            _ => {
                path.push(&source[range]);
                leaf = true;
            }
        }
    }
    Some(paths)
}
