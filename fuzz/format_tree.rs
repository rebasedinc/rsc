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

/// Rust 2015 resolves an import or restricted visibility from the crate root.
fn omit_root<'a>(tokens: &mut (impl Iterator<Item = Element<'a>> + Clone), edition: Edition) {
    if edition != Edition::E2015 {
        return;
    }
    let mut path = tokens.clone();
    if let (
        Some(Element::Token(Kind::Punct(b':'), first)),
        Some(Element::Token(Kind::Punct(b':'), second)),
        Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Punct(b'*' | b'{'), _)),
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

/// A type that holds an empty binder and the type behind it.
fn empty_binder(node: SyntaxNode<'_>) -> bool {
    let mut children = significant(node);
    node.kind() == NodeKind::Type
        && matches!(children.next(), Some(Element::Token(Kind::Keyword, _)))
        && matches!(children.next(), Some(Element::Node(n)) if n.kind() == NodeKind::Generics && significant(n).take(3).count() == 2)
        && matches!(children.next(), Some(Element::Node(n)) if n.kind() == NodeKind::Type)
        && children.next().is_none()
}

/// The keyword at the start of an expression.
fn keyword(expr: SyntaxNode<'_>) -> &[u8] {
    match significant(expr).next() {
        Some(Element::Token(Kind::Keyword, word)) if expr.kind() == NodeKind::Expression => {
            let start = expr.range().start;
            &expr.text()[word.start - start..word.end - start]
        }
        _ => b"",
    }
}

fn match_expression(node: SyntaxNode<'_>) -> bool {
    keyword(node) == b"match"
}

fn jump(expr: SyntaxNode<'_>) -> bool {
    matches!(keyword(expr), b"return" | b"break" | b"continue")
}

/// A loop without a value. The semicolon behind it has no effect.
fn plain_loop(expr: SyntaxNode<'_>) -> bool {
    let value = |n: SyntaxNode<'_>| keyword(n) == b"break" && n.child_nodes().next().is_some();
    match keyword(expr) {
        b"while" | b"for" => true,
        b"loop" => !expr.descendants().any(value),
        _ => false,
    }
}

/// A match arm or untyped closure can omit a block around one tail expression.
/// Returns the statement, which can hold attributes and a label, and its expression.
fn tail_value<'a>(node: SyntaxNode<'a>, block: SyntaxNode<'a>, arm: bool) -> Option<(SyntaxNode<'a>, SyntaxNode<'a>)> {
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
    let empty = |e: &Element<'_>| matches!(e, Element::Node(n) if n.kind() == NodeKind::Statement && n.text() == b";");
    let mut body = significant(block).filter(|e| !empty(e));
    let (
        Some(Element::Token(Kind::Punct(b'{'), _)),
        Some(Element::Node(stmt)),
        Some(Element::Token(Kind::Punct(b'}'), _)),
        None,
    ) = (body.next(), body.next(), body.next(), body.next())
    else {
        return None;
    };
    let mut children = significant(stmt).skip_while(front);
    match (stmt.kind(), children.next(), children.next()) {
        (NodeKind::Statement, Some(Element::Node(expr)), None | Some(Element::Token(Kind::Punct(b';'), _)))
            if (jump(expr) || plain_loop(expr)) && children.next().is_none() =>
        {
            Some((stmt, expr))
        }
        (NodeKind::Statement, Some(Element::Node(expr)), None)
            if matches!(
                expr.kind(),
                NodeKind::Expression
                    | NodeKind::Path
                    | NodeKind::Literal
                    | NodeKind::Postfix
                    | NodeKind::Aggregate
                    | NodeKind::Prefix
                    | NodeKind::Binary
                    | NodeKind::Range
                    | NodeKind::Block
            ) =>
        {
            Some((stmt, expr))
        }
        _ => None,
    }
}

/// An expression that can start with an operand.
fn operation(node: SyntaxNode<'_>) -> bool {
    matches!(node.kind(), NodeKind::Binary | NodeKind::Range | NodeKind::Postfix)
}

/// The attributes of the first operand. In a statement, they stand in front of the operation.
fn operand_attributes(expr: SyntaxNode<'_>) -> impl Iterator<Item = SyntaxNode<'_>> {
    let mut first = expr;
    while let Some(Element::Node(inner)) = significant(first).next()
        && operation(inner)
    {
        first = inner;
    }
    significant(first).map_while(|e| match e {
        Element::Node(n) if n.kind() == NodeKind::Attribute => Some(n),
        _ => None,
    })
}

/// An attribute of an expression, or one of the two tokens in front of a labelled loop or block.
fn front(e: &Element<'_>) -> bool {
    match e {
        Element::Token(kind, _) => matches!(kind, Kind::Lifetime | Kind::RawLifetime | Kind::Punct(b':')),
        Element::Node(n) => n.kind() == NodeKind::Attribute,
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Previous {
    Other,
    Extern,
    ArmArrow,
    ArmBody,
    ClosureParameter,
    Label,
}

fn events<'a>(tree: &'a SyntaxTree<'_>) -> Vec<Event<'a>> {
    let mut events = Vec::new();
    walk(tree.root(), tree, &mut events);
    for event in &mut events {
        if let Event::Imports(paths) | Event::Crates(paths) = event {
            paths.sort_unstable();
        }
    }
    events
}

/// Add the events inside `root`.
fn walk<'a>(root: SyntaxNode<'a>, tree: &'a SyntaxTree<'_>, events: &mut Vec<Event<'a>>) {
    let mut stack = vec![(root, significant(root).peekable(), false, false, Previous::Other)];
    while let Some((node, children, parentheses, saw_comma, prior)) = stack.last_mut() {
        match children.next() {
            Some(Element::Node(inner)) if inner.kind() == NodeKind::Attribute && operation(*node) => {}
            Some(Element::Node(inner)) => {
                let arm = *prior == Previous::ArmArrow;
                let mut labelled = *prior == Previous::Label;
                let body = arm || labelled && match_expression(*node);
                let mut inner = inner;
                while !labelled && let Some((stmt, tail)) = tail_value(*node, inner, arm) {
                    for e in significant(stmt).take_while(front) {
                        match e {
                            Element::Token(kind, r) => {
                                events.push(Event::Token(kind, &tree.source()[r]));
                                labelled = true;
                            }
                            Element::Node(attribute) => {
                                events.push(Event::Enter(attribute.kind()));
                                walk(attribute, tree, events);
                            }
                        }
                    }
                    inner = tail;
                }
                *prior = if arm && inner.kind() == NodeKind::Attribute {
                    Previous::ArmArrow
                } else if body {
                    Previous::ArmBody
                } else if node.kind() == NodeKind::Expression && inner.kind() == NodeKind::Parameter {
                    Previous::ClosureParameter
                } else {
                    Previous::Other
                };
                // `S { x: x }` and `S { x }` initialize the same field.
                if node.kind() == NodeKind::Aggregate
                    && inner.kind() == NodeKind::Path
                    && let [
                        ..,
                        Event::Token(Kind::Ident | Kind::RawIdent, name),
                        Event::Token(Kind::Punct(b':'), _),
                    ] = events.as_slice()
                    && *name == inner.text()
                {
                    events.pop();
                    continue;
                }
                // Empty item parameters and path arguments have no elements. Keep precise captures.
                if inner.kind() == NodeKind::Statement && inner.text() == b";"
                    || inner.kind() == NodeKind::Where && inner.text() == b"where"
                {
                    continue;
                }
                if inner.kind() == NodeKind::Generics
                    && matches!(node.kind(), NodeKind::Item | NodeKind::Path | NodeKind::Postfix)
                    && inner.text().starts_with(b"<")
                    && inner.text().ends_with(b">")
                    && significant(inner).take(3).count() == 2
                {
                    match events.as_slice() {
                        [
                            ..,
                            Event::Token(Kind::Ident | Kind::RawIdent | Kind::Punct(b'_'), _)
                            | Event::Token(Kind::Keyword, b"impl" | b"Self" | b"self" | b"super" | b"crate"),
                        ] => continue,
                        [.., Event::Token(_, b":"), Event::Token(_, b":")] if node.kind() != NodeKind::Item => {
                            events.truncate(events.len() - 2);
                            continue;
                        }
                        _ => {}
                    }
                }
                if let Some(binding) = external_crate(inner, tree.source()) {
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
                // A type can have `::` in front of its arguments. An expression needs it, so it has another tree there.
                if inner.kind() == NodeKind::Generics
                    && node.kind() == NodeKind::Path
                    && matches!(events.as_slice(), [.., Event::Token(_, b":"), Event::Token(_, b":")])
                {
                    events.truncate(events.len() - 2);
                }
                let transparent = grouping(inner)
                    || empty_binder(inner)
                    || inner.kind() == NodeKind::Pattern
                        && inner.text().starts_with(b"|")
                        && inner.child_nodes().count() == 1;
                if operation(inner) && !(operation(*node) && inner.range().start == node.range().start) {
                    for attribute in operand_attributes(inner) {
                        events.push(Event::Enter(attribute.kind()));
                        walk(attribute, tree, events);
                    }
                }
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
                    if inner.kind() == NodeKind::Pattern {
                        children.next_if(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _)));
                    } else if inner.kind() == NodeKind::Path && node.kind() == NodeKind::Visibility {
                        omit_root(&mut children, tree.edition());
                    }
                    stack.push((inner, children, transparent, false, Previous::Other));
                }
            }
            Some(Element::Token(kind, range)) => {
                let text = &tree.source()[range.clone()];
                if node.kind() == NodeKind::Visibility
                    && text == b"in"
                    && let Some(Element::Node(path)) = children.peek()
                    && is_keyword(path.text())
                {
                    events.push(Event::Token(Kind::Keyword, path.text()));
                    children.next();
                    continue;
                }
                // Rust lowers an empty binder and an omitted one to the same parameter list. A closure is different.
                if node.kind() != NodeKind::Expression
                    && text == b"for"
                    && let Some(Element::Node(args)) = children.peek()
                    && args.kind() == NodeKind::Generics
                    && tree.source()[range.end..args.range().start].trim_ascii().is_empty()
                    && args.tokens().filter(|(kind, _)| *kind != Kind::Whitespace).count() == 2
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
                    && significant(*node)
                        .any(|child| matches!(child, Element::Node(expr) if jump(expr) || plain_loop(expr)))
                {
                    continue;
                }
                if *parentheses && matches!(kind, Kind::Punct(b'(' | b')')) {
                    continue;
                }
                // `Fn::(u8)` is a type. In an expression or a pattern, the list without `::` is no part of the path.
                if kind == Kind::Punct(b'(')
                    && node.kind() == NodeKind::Path
                    && matches!(events.as_slice(), [.., Event::Token(_, b":"), Event::Token(_, b":")])
                {
                    events.truncate(events.len() - 2);
                }
                if text == b"+" && last_plus(*node, children.peek()) {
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
                let text = spelling(kind, text);
                events.push(Event::Token(kind, text));
                *prior = if text == b"extern" {
                    Previous::Extern
                } else if text == b">" && match_expression(*node) {
                    Previous::ArmArrow
                } else if matches!(kind, Kind::Lifetime | Kind::RawLifetime)
                    || text == b":" && *prior == Previous::Label
                {
                    Previous::Label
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
}

/// Is this `+` the last mark of a list of bounds?
fn last_plus(node: SyntaxNode<'_>, next: Option<&Element<'_>>) -> bool {
    matches!(
        node.kind(),
        NodeKind::Generics | NodeKind::Where | NodeKind::Type | NodeKind::Item
    ) && match next {
        None => true,
        Some(Element::Token(kind, _)) => matches!(kind, Kind::Punct(b',' | b'>' | b'=' | b';' | b'{' | b')')),
        Some(Element::Node(n)) => matches!(n.kind(), NodeKind::Where | NodeKind::Block),
    }
}

/// Two spaces at the end of a documentation row are a line break in Markdown. One space has no meaning.
fn spelling(kind: Kind, text: &[u8]) -> &[u8] {
    match kind {
        Kind::Shebang => text.trim_ascii_end(),
        Kind::LineComment(_) if !text.ends_with(b"  ") => text.trim_ascii_end(),
        _ => text,
    }
}

fn trivia(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
    )
}

/// `pub(in crate)` and `pub(crate)` name one scope.
fn is_keyword(scope: &[u8]) -> bool {
    matches!(scope, b"crate" | b"self" | b"super")
}

/// Add a token of an attribute. A comma in front of a closing parenthesis is optional, and the macro check compares it
/// for the attributes that can see it.
fn push_word<'a>(words: &mut Vec<&'a [u8]>, word: &'a [u8]) {
    if word == b")" && words.last() == Some(&b",".as_slice()) {
        words.pop();
    }
    words.push(word);
}

/// The tokens of an attribute or a visibility without white space and comments.
fn spellings<'a>(node: SyntaxNode<'a>, source: &'a [u8]) -> Vec<&'a [u8]> {
    let mut words = Vec::new();
    for (kind, r) in node.tokens().filter(|(kind, _)| !trivia(*kind)) {
        push_word(&mut words, spelling(kind, &source[r]));
    }
    if node.kind() == NodeKind::Visibility && matches!(words[..], [_, _, b"in", scope, _] if is_keyword(scope)) {
        words.remove(2);
    }
    words
}

/// The tokens of an `extern crate` item that can move. With `#[macro_use]` it binds macros for the items behind it.
fn external_crate<'a>(item: SyntaxNode<'a>, source: &'a [u8]) -> Option<Vec<&'a [u8]>> {
    let front = |e: &Element<'_>| matches!(e, Element::Node(n) if matches!(n.kind(), NodeKind::Attribute | NodeKind::Visibility));
    let mut words = significant(item).skip_while(front).map_while(|e| match e {
        Element::Token(Kind::Keyword, r) => Some(&source[r]),
        _ => None,
    });
    if item.kind() != NodeKind::Item || words.next()? != b"extern" || words.next()? != b"crate" {
        return None;
    }
    let binding: Vec<&[u8]> = significant(item)
        .flat_map(|e| match e {
            Element::Node(n) => spellings(n, source),
            Element::Token(kind, r) => vec![spelling(kind, &source[r])],
        })
        .collect();
    let macros = binding.windows(3).any(|w| matches!(w, [b"#", b"[", b"macro_use"]));
    (!macros).then_some(binding)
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
            if trivia(kind) {
                continue;
            }
            let punct = matches!(kind, Kind::Punct(b) if !b"()[]{}_".contains(&b));
            if punct_end == Some(r.start) && (punct || matches!(kind, Kind::Lifetime | Kind::RawLifetime)) {
                path.push(&[][..]);
            }
            punct_end = punct.then_some(r.end);
            push_word(&mut path, spelling(kind, &source[r]));
        }
        head = tokens.next()?;
    }
    if let Element::Node(visibility) = head {
        if visibility.kind() != NodeKind::Visibility {
            return None;
        }
        path.extend(spellings(visibility, source));
        head = tokens.next()?;
    }
    if !matches!(head, Element::Token(Kind::Keyword, span) if &source[span.clone()] == b"use") {
        return None;
    }
    omit_root(&mut tokens, tree.edition());
    let mut groups = vec![(path.len(), 0)];
    let mut paths = Vec::new();
    let mut leaf = false;
    while let Some(token) = tokens.next() {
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
                    // An alias equal to the imported name binds the same name.
                    if let [.., name, b"as", alias] = path.as_slice()
                        && name.strip_prefix(b"r#").unwrap_or(name) == alias.strip_prefix(b"r#").unwrap_or(alias)
                    {
                        path.truncate(path.len() - 2);
                    }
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
        // `use {::a, ::b}` starts each path at the crate root too.
        if !leaf && path.len() == groups[0].0 {
            omit_root(&mut tokens, tree.edition());
        }
    }
    Some(paths)
}
