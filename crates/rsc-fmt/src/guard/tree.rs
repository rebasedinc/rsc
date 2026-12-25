//! Compares the grammatical structure of a layout with its source.
//! The formatter guide lists the permitted spelling and list rewrites.

use alloc::vec;
use alloc::vec::Vec;
use core::hash::{Hash, Hasher};
use core::ops::Range;
use rsc_syntax::{Base, Doc, Edition, Element, Kind, Literal, NodeKind, SyntaxNode, SyntaxTree};

#[derive(Hash)]
enum Event<'a> {
    Enter(NodeKind),
    Leave,
    Token(Kind, &'a [u8]),
    Attribute(Vec<&'a [u8]>),
    Imports(Vec<Vec<&'a [u8]>>),
    Crates(Vec<Vec<&'a [u8]>>),
}

/// A digest of a sequence. Each step keeps two different states apart, so one changed word always changes the result.
#[derive(Clone, Copy, Default)]
pub(super) struct Digest(u64);

impl Hasher for Digest {
    fn write(&mut self, bytes: &[u8]) {
        // The case of the letters in an integer such as `0xAb` has no meaning. This bit makes a letter lowercase.
        let lower = if bytes.starts_with(b"0x") {
            0x2020_2020_2020_2020
        } else {
            0
        };
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.write_u64(u64::from_le_bytes(*word) | lower);
        }
        if !rest.is_empty() {
            let mut last = [0; 8];
            last[..rest.len()].copy_from_slice(rest);
            self.write_u64(u64::from_le_bytes(last) | lower);
        }
    }

    fn write_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, word: usize) {
        self.write_u64(word as u64);
    }

    fn write_isize(&mut self, word: isize) {
        self.write_usize(word.cast_unsigned());
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// The most events that wait for the digest. A later token changes at most the last two.
const WAITING: usize = 64;

/// The events of a tree in their order. A digest replaces the old ones, so a long file needs no list of all events.
#[derive(Default)]
struct Events<'a> {
    /// The last events, each with the source of its element.
    last: Vec<(Event<'a>, Range<usize>)>,
    digest: Digest,
    /// The source of the element that the walk reads.
    at: Range<usize>,
    /// The reader of the digest of each event. Without one, `digest` is the digest of all events.
    each: Option<&'a mut dyn FnMut(Range<usize>, u64)>,
}

impl<'a> Events<'a> {
    fn push(&mut self, event: Event<'a>) {
        if self.last.len() == WAITING {
            self.settle(WAITING - 2);
        }
        self.last.push((event, self.at.clone()));
    }

    /// Add an attribute. Adjacent derives are one list: they expand in the same order.
    fn attribute(&mut self, node: SyntaxNode<'a>, source: &'a [u8]) {
        let words = spellings(node, source);
        let derive = |words: &[&[u8]]| matches!(words, [b"#", b"[", b"derive", b"(", .., b")", b"]"]);
        match self.last.last_mut() {
            Some((Event::Attribute(last), _)) if derive(last) && derive(&words) => {
                last.truncate(last.len() - 2);
                if last.len() > 4 && words.len() > 6 {
                    last.push(b",");
                }
                last.extend(&words[4..]);
            }
            _ => self.push(Event::Attribute(words)),
        }
    }

    /// Remove the last `count` events.
    fn cut(&mut self, count: usize) {
        self.last.truncate(self.last.len() - count);
    }

    /// Move the first `count` events to the digest.
    fn settle(&mut self, count: usize) {
        for (mut event, at) in self.last.drain(..count) {
            match &mut event {
                Event::Imports(paths) => {
                    paths.sort_unstable();
                    // Two equal imports bind the same name.
                    paths.dedup();
                }
                Event::Crates(crates) => crates.sort_unstable(),
                _ => {}
            }
            if let Some(each) = &mut self.each {
                let mut digest = Digest::default();
                event.hash(&mut digest);
                each(at, digest.finish());
            } else {
                event.hash(&mut self.digest);
            }
        }
    }

    /// Read a complete tree.
    fn read(mut self, tree: &'a SyntaxTree<'_>) -> Self {
        walk(tree.root(), tree, &mut self);
        self.settle(self.last.len());
        self
    }
}

/// The source of the first element that has another structure in `after`.
pub(super) fn difference(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>) -> Option<Range<usize>> {
    let digest = |tree| Events::default().read(tree).digest.finish();
    if digest(before) == digest(after) {
        return None;
    }
    // Only a defect of a layout rule gets here, so the second walk can keep a digest for each event.
    let [old, new] = [before, after].map(|tree| {
        let mut all = Vec::new();
        elements(tree, &mut |at, digest| all.push((at, digest)));
        all
    });
    let same = old.iter().zip(&new).take_while(|(a, b)| a.1 == b.1).count();
    let end = before.source().len();
    Some(old.into_iter().nth(same).map_or(end..end, |(at, _)| at))
}

/// Give `each` the place and a digest of each element of a tree, in the order of the source. Adjacent imports are one
/// element, and so are the input of a macro and an attribute. A mark that a layout can add or remove is none.
pub(super) fn elements<'a>(tree: &'a SyntaxTree<'_>, each: &'a mut dyn FnMut(Range<usize>, u64)) {
    let events = Events {
        each: Some(each),
        ..Events::default()
    };
    events.read(tree);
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

pub(super) fn match_expression(node: SyntaxNode<'_>) -> bool {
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
    GenericParameter,
    Label,
}

/// Add the events inside `root`.
fn walk<'a>(root: SyntaxNode<'a>, tree: &'a SyntaxTree<'_>, events: &mut Events<'a>) {
    let mut stack = vec![(root, significant(root).peekable(), false, false, Previous::Other)];
    while let Some((node, children, parentheses, saw_comma, prior)) = stack.last_mut() {
        let next = children.next();
        if let Some(Element::Node(n)) = &next {
            events.at = n.range();
        } else if let Some(Element::Token(_, range)) = &next {
            events.at = range.clone();
        }
        match next {
            Some(Element::Node(inner)) if inner.kind() == NodeKind::Attribute => {
                if !operation(*node) {
                    events.attribute(inner, tree.source());
                }
            }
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
                            Element::Node(attribute) => events.attribute(attribute, tree.source()),
                        }
                    }
                    inner = tail;
                }
                *prior = if body {
                    Previous::ArmBody
                } else if node.kind() == NodeKind::Expression && inner.kind() == NodeKind::Parameter {
                    Previous::ClosureParameter
                } else if matches!(inner.kind(), NodeKind::TypeParameter | NodeKind::LifetimeParameter) {
                    Previous::GenericParameter
                } else {
                    Previous::Other
                };
                // `S { x: x }` and `S { x }` initialize the same field.
                if node.kind() == NodeKind::Aggregate
                    && inner.kind() == NodeKind::Path
                    && let [
                        ..,
                        (Event::Token(Kind::Ident | Kind::RawIdent, name), _),
                        (Event::Token(Kind::Punct(b':'), _), _),
                    ] = events.last.as_slice()
                    && *name == inner.text()
                {
                    events.cut(1);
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
                    match events.last.as_slice() {
                        [
                            ..,
                            (
                                Event::Token(Kind::Ident | Kind::RawIdent | Kind::Punct(b'_'), _)
                                | Event::Token(Kind::Keyword, b"impl" | b"Self" | b"self" | b"super" | b"crate"),
                                _,
                            ),
                        ] => continue,
                        last if separator(last) && node.kind() != NodeKind::Item => {
                            events.cut(2);
                            continue;
                        }
                        _ => {}
                    }
                }
                if let Some(binding) = external_crate(inner, tree.source()) {
                    if let Some((Event::Crates(group), _)) = events.last.last_mut() {
                        group.push(binding);
                    } else {
                        events.push(Event::Crates(vec![binding]));
                    }
                    continue;
                }
                if inner.kind() == NodeKind::Item
                    && let Some(paths) = import_paths(inner, tree)
                {
                    if let Some((Event::Imports(group), _)) = events.last.last_mut() {
                        group.extend(paths);
                    } else {
                        events.push(Event::Imports(paths));
                    }
                    continue;
                }
                // A type can have `::` in front of its arguments. An expression needs it, so it has another tree there.
                if inner.kind() == NodeKind::Generics && node.kind() == NodeKind::Path && separator(&events.last) {
                    events.cut(2);
                }
                let transparent = grouping(inner)
                    || empty_binder(inner)
                    || inner.kind() == NodeKind::Pattern
                        && inner.text().starts_with(b"|")
                        && inner.child_nodes().count() == 1;
                if operation(inner) && !(operation(*node) && inner.range().start == node.range().start) {
                    for attribute in operand_attributes(inner) {
                        events.attribute(attribute, tree.source());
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
                    // `macro m { (a) => { b } }` has one group and `macro m(a) { b }` two.
                    if let [.., (Event::Enter(NodeKind::TokenTree), _), (Event::Leave, _), _] = events.last.as_slice() {
                        events.cut(1);
                    } else {
                        events.push(Event::Leave);
                    }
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
                if kind == Kind::Punct(b'(') && node.kind() == NodeKind::Path && separator(&events.last) {
                    events.cut(2);
                }
                if last_mark(text, *node, *prior, children.peek()) {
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
                if kind == Kind::Frontmatter {
                    // A space behind a fence has no meaning. The rows between the fences belong to Cargo.
                    let (fence, rows) = text.split_at(text.iter().position(|b| *b == b'\n').unwrap_or(text.len()));
                    events.push(Event::Token(kind, fence.trim_ascii_end()));
                    events.push(Event::Token(kind, rows.trim_ascii_end()));
                    continue;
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

/// Does `::` end these events?
fn separator(events: &[(Event<'_>, Range<usize>)]) -> bool {
    matches!(events, [.., (Event::Token(_, b":"), _), (Event::Token(_, b":"), _)])
}

/// Is this the last `+` of a list of bounds, or the colon of a list without a bound? A predicate needs that colon, and in
/// an argument such as `Item:` it has a meaning.
fn last_mark(mark: &[u8], node: SyntaxNode<'_>, prior: Previous, next: Option<&Element<'_>>) -> bool {
    let ends_bounds = match mark {
        b"+" => matches!(
            node.kind(),
            NodeKind::Generics | NodeKind::Where | NodeKind::Type | NodeKind::Item
        ),
        b":" => node.kind() == NodeKind::Item || prior == Previous::GenericParameter,
        _ => false,
    };
    ends_bounds
        && match next {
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

pub(super) fn trivia(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
    )
}

/// Can this mark be a part of an operator with more marks? A macro can see that such a mark touches the next one.
pub(super) fn mark(kind: Kind) -> bool {
    matches!(kind, Kind::Punct(b) if !b"()[]{}_,;?".contains(&b))
}

/// Can a macro see that this token touches the mark in front of it?
pub(super) fn joins(kind: Kind) -> bool {
    mark(kind) || matches!(kind, Kind::Lifetime | Kind::RawLifetime)
}

/// `pub(in crate)` and `pub(crate)` name one scope.
fn is_keyword(scope: &[u8]) -> bool {
    matches!(scope, b"crate" | b"self" | b"super")
}

/// The tokens of an attribute or a visibility without white space and comments. An empty word stands between two marks
/// that touch. A comma in front of a closing parenthesis is optional.
fn spellings<'a>(node: SyntaxNode<'a>, source: &'a [u8]) -> Vec<&'a [u8]> {
    let mut words: Vec<&[u8]> = Vec::new();
    let mut touched = None;
    for (kind, r) in node.tokens().filter(|(kind, _)| !trivia(*kind)) {
        if touched == Some(r.start) && joins(kind) && words.len() > 1 {
            words.push(b"");
        }
        touched = mark(kind).then_some(r.end);
        let word = spelling(kind, &source[r]);
        words.pop_if(|last| word == b")" && *last == b",");
        words.push(word);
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
        path.extend(spellings(attr, source));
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
                    let mut binding = path.clone();
                    let root = groups[0].0;
                    let name = root + if path[root..].starts_with(&[b":", b":"]) { 2 } else { 0 };
                    // Since Rust 2018, one name is a crate. Then `a` and `a::{self}` import the same.
                    if tree.edition() >= Edition::E2018 && matches!(path[name..], [_, b":", b":", b"self", ..]) {
                        binding.drain(name + 1..name + 4);
                    }
                    paths.push(binding);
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
