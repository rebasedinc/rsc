//! Compares the token trees visible to macros in a layout and in its source.

use super::tree;
use crate::observable::{Rebound, inert, standard_test};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use core::iter::{Peekable, from_fn, once};
use core::ops::Range;
use rsc_syntax::{Doc, Edition, Element, Kind, NodeKind, SyntaxNode, SyntaxTree, lex, parse};

/// The macro that reads a group of tokens.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Reader<'a> {
    /// The macro can see each token, and whether two marks touch.
    Exact,
    /// This macro of the standard library reads its input only as Rust.
    Rust(&'a [u8]),
    /// The compiler reads the rules of a definition. The macros that a body calls read a part of it.
    Definition,
    /// The compiler reads the branches of `cfg_select!`. A macro with this name can read each brace and comma.
    Select,
    /// The compiler reads a list of names. It can end with a comma.
    List,
}

/// Tokens that a macro reads, and whether they belong to an import or an external crate with an attribute. Such an item
/// can move.
type Group<'a> = (Range<usize>, bool, Reader<'a>);

/// The source of the first group of tokens that has other tokens in `after`.
pub(super) fn difference(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>) -> Option<Range<usize>> {
    lost_group(
        before,
        after,
        bindings(before.root(), before.source(), before.edition()),
    )
}

fn lost_group(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>, rebound: Rebound) -> Option<Range<usize>> {
    let (edition, end) = (before.edition(), before.source().len());
    let mut old = groups(before, rebound).into_iter().peekable();
    let mut new = groups(after, rebound).into_iter().peekable();
    loop {
        match (old.next(), new.next()) {
            (None, None) => return None,
            (Some((at, import, reader)), Some((to, other, next))) if import == other && (import || reader == next) => {
                let (left, right) = (&before.source()[at.clone()], &after.source()[to]);
                let same = left == right
                    || match reader {
                        _ if import => {
                            import_groups((left, reader), &mut old, before)
                                == import_groups((right, next), &mut new, after)
                        }
                        Reader::Exact => tokens(left, edition).eq(tokens(right, edition)),
                        Reader::Rust(name) => same_rust(name, left, right, edition, rebound),
                        Reader::Definition => same_definition(left, right, edition, rebound),
                        Reader::Select => same_branches(left, right, edition, rebound),
                        Reader::List => list(left, edition) == list(right, edition),
                    };
                if !same {
                    return Some(at);
                }
            }
            (old, _) => return Some(old.map_or(end..end, |(at, ..)| at)),
        }
    }
}

/// Do both trees have the same structure, and does each macro in them read the same tokens?
fn same_trees(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>, rebound: Rebound) -> bool {
    tree::difference(before, after).is_none() && lost_group(before, after, rebound).is_none()
}

/// Compare the input of a macro of the standard library as Rust.
fn same_rust(name: &[u8], left: &[u8], right: &[u8], edition: Edition, rebound: Rebound) -> bool {
    // `vec!(..)` and `vec!{..}` can become `vec![..]`.
    if left[0] != right[0] && !(name.ends_with(b"vec") && right[0] == b'[') {
        return false;
    }
    let (Some(old), Some(new)) = (as_rust(name, left, edition), as_rust(name, right, edition)) else {
        return definition(inside(left), edition, rebound) == definition(inside(right), edition, rebound);
    };
    let (old, new) = (parse(&old, edition), parse(&new, edition));
    same_trees(&old, &new, rebound)
}

/// A function that holds the input of a macro as the arguments of a call, as an array or as a match.
fn as_rust(name: &[u8], group: &[u8], edition: Edition) -> Option<Vec<u8>> {
    let input = inside(group);
    let accepted = |source: Vec<u8>| {
        let rejected = parse(&source, edition).diagnostics().iter().any(|d| d.rejects_parse());
        (!rejected).then_some(source)
    };
    if name.ends_with(b"vec") {
        return accepted([b"fn f(){[", input, b"\n];}"].concat());
    }
    if !name.ends_with(b"matches") {
        return accepted([b"fn f(){g(", input, b"\n);}"].concat());
    }
    // The first comma behind a complete expression separates it from the pattern.
    lex(input, edition)
        .filter(|t| t.kind == Kind::Punct(b','))
        .find_map(|t| {
            let (value, pattern) = (&input[..t.range.start], &input[t.range.end..]);
            let pattern = pattern.trim_ascii_end();
            let pattern = pattern.strip_suffix(b",").unwrap_or(pattern);
            accepted([b"fn f(){match (", value, b"\n){", pattern, b"\n=>{}}}"].concat())
        })
}

/// Compare two pieces of code as the body of a function. No other text is equal.
fn same_code(left: &[u8], right: &[u8], edition: Edition, rebound: Rebound) -> bool {
    let function = |text: &[u8]| [b"fn f(){", text, b"\n}"].concat();
    let (left, right) = (function(left), function(right));
    let (old, new) = (parse(&left, edition), parse(&right, edition));
    let valid = |tree: &SyntaxTree<'_>| !tree.diagnostics().iter().any(|d| d.rejects_parse());
    let mut inner = bindings(old.root(), old.source(), edition);
    inner.join(rebound);
    valid(&old) && valid(&new) && same_trees(&old, &new, inner)
}

/// The tokens of a text. A group in delimiters is one part.
fn parts(source: &[u8], edition: Edition) -> Vec<Range<usize>> {
    let mut depth = 0_usize;
    let mut found: Vec<Range<usize>> = Vec::new();
    for t in lex(source, edition).filter(|t| !trivia(t.kind)) {
        let close = matches!(t.kind, Kind::Punct(b')' | b']' | b'}'));
        depth -= usize::from(close);
        match found.last_mut() {
            Some(last) if close || depth > 0 => last.end = t.range.end,
            _ => found.push(t.range.clone()),
        }
        depth += usize::from(matches!(t.kind, Kind::Punct(b'(' | b'[' | b'{')));
    }
    found
}

/// The text between the delimiters of a group.
fn inside(group: &[u8]) -> &[u8] {
    &group[1..group.len() - 1]
}

/// A rule of a definition: the matcher, the body, and the mark behind the body.
type Rule<'a> = (&'a [u8], &'a [u8], Option<&'a [u8]>);

/// The rules of `macro_rules! name { .. }`, `macro name { .. }` or `macro name(..) { .. }`.
fn rules(source: &[u8], edition: Edition) -> Option<Vec<Rule<'_>>> {
    let text = |source: &'_ [u8]| -> Vec<Range<usize>> { parts(source, edition) };
    let outer = text(source);
    if let [matcher, body] = outer.as_slice() {
        return Some(vec![(&source[matcher.clone()], &source[body.clone()], None)]);
    }
    let [all] = outer.as_slice() else { return None };
    let source = inside(&source[all.clone()]);
    let found: Vec<&[u8]> = text(source).into_iter().map(|r| &source[r]).collect();
    let mut rest = found.as_slice();
    let mut rules = Vec::new();
    while let [matcher, b"=", b">", body, tail @ ..] = rest {
        let mark = tail.first().copied().filter(|t| matches!(*t, b";" | b","));
        rules.push((*matcher, *body, mark));
        rest = &tail[usize::from(mark.is_some())..];
    }
    // The mark behind the last rule is optional.
    rules.last_mut()?.2 = None;
    rest.is_empty().then_some(rules)
}

/// Compare macro definitions. Each matcher keeps its tokens, and each body is Rust with names.
fn same_definition(left: &[u8], right: &[u8], edition: Edition, rebound: Rebound) -> bool {
    if definition(left, edition, rebound) == definition(right, edition, rebound) {
        return true;
    }
    let (Some(old), Some(new)) = (rules(left, edition), rules(right, edition)) else {
        return false;
    };
    old.len() == new.len()
        && old.iter().zip(&new).all(|(a, b)| {
            let same = a.2 == b.2 && tokens(a.0, edition).eq(tokens(b.0, edition));
            same && (definition(inside(a.1), edition, rebound) == definition(inside(b.1), edition, rebound)
                || same_body(a.0, inside(a.1), inside(b.1), edition, rebound))
        })
}

/// Compare the bodies of two rules as Rust.
fn same_body(matcher: &[u8], left: &[u8], right: &[u8], edition: Edition, rebound: Rebound) -> bool {
    let (Some(old), Some(new)) = (named(left, edition), named(right, edition)) else {
        return false;
    };
    braced_names(matcher, left, edition) == braced_names(matcher, right, edition)
        && empty_statements(&old, edition) == empty_statements(&new, edition)
        && same_code(&old, &new, edition, rebound)
}

/// A body with an identifier for each of its names. Nothing when it has a repetition.
fn named(body: &[u8], edition: Edition) -> Option<Vec<u8>> {
    let mut found = Vec::with_capacity(body.len());
    let mut tokens = lex(body, edition);
    while let Some(t) = tokens.next() {
        if t.kind != Kind::Punct(b'$') {
            found.extend_from_slice(&body[t.range]);
            continue;
        }
        let name = tokens
            .next()
            .filter(|n| matches!(n.kind, Kind::Ident | Kind::Keyword))?;
        found.extend_from_slice(b" dollar_");
        found.extend_from_slice(&body[name.range]);
        found.push(b' ');
    }
    Some(found)
}

/// The names that stand alone in braces. A name that the matcher declares as an expression can lose its braces.
fn braced_names<'a>(matcher: &[u8], body: &'a [u8], edition: Edition) -> Vec<&'a [u8]> {
    let declared: Vec<_> = tokens(matcher, edition).map(|t| t.1).collect();
    let expression = |name: &[u8]| {
        declared.windows(4).any(|w| {
            matches!(w, [b"$", n, b":", b"expr" | b"expr_2021" | b"literal" | b"ident" | b"path" | b"block"] if *n == name)
        })
    };
    let body: Vec<_> = tokens(body, edition).map(|t| t.1).collect();
    body.windows(4)
        .filter_map(|w| match w {
            [b"{", b"$", name, b"}"] if !expression(name) => Some(*name),
            _ => None,
        })
        .collect()
}

/// A caller can expect the lint for an empty statement of a definition.
fn empty_statements(body: &[u8], edition: Edition) -> usize {
    let source = [b"fn f(){", body, b"\n}"].concat();
    let tree = parse(&source, edition);
    let empty = |n: &SyntaxNode<'_>| n.kind() == NodeKind::Statement && n.text() == b";";
    tree.root().descendants().filter(empty).count()
}

/// A branch of `cfg_select!`: the predicate, the body, and whether a comma follows.
type Branch<'a> = (&'a [u8], &'a [u8], bool);

fn branches(source: &[u8], edition: Edition) -> Option<Vec<Branch<'_>>> {
    let source = inside(source);
    let found = parts(source, edition);
    let text = |i: usize| &source[found[i].clone()];
    let arrow = |i: &usize| text(*i) == b"=" && text(*i + 1) == b">" && found[*i].end == found[*i + 1].start;
    let arrows: Vec<usize> = (1..found.len().saturating_sub(2)).filter(arrow).collect();
    // A predicate is a word, `word(..)` or `word = "text"`.
    let start = |arrow: usize| {
        let behind = text(arrow - 1)[0];
        let words = if behind == b'(' {
            2
        } else if behind == b'"' {
            3
        } else {
            1
        };
        arrow.checked_sub(words)
    };
    let mut found_branches = Vec::new();
    let mut at = 0;
    for (i, &arrow) in arrows.iter().enumerate() {
        if start(arrow)? != at {
            return None;
        }
        let next = arrows.get(i + 1).map_or(Some(found.len()), |next| start(*next))?;
        let comma = next
            .checked_sub(1)
            .is_some_and(|last| last > arrow + 1 && text(last) == b",");
        let last = next - usize::from(comma);
        if last < arrow + 3 {
            return None;
        }
        let range = |from: usize, to: usize| &source[found[from].start..found[to - 1].end];
        found_branches.push((range(at, arrow), range(arrow + 2, last), comma));
        at = next;
    }
    (at == found.len()).then_some(found_branches)
}

/// Compare the branches of `cfg_select!`. Each brace around a body and each comma behind it stays.
fn same_branches(left: &[u8], right: &[u8], edition: Edition, rebound: Rebound) -> bool {
    if tokens(left, edition).eq(tokens(right, edition)) {
        return true;
    }
    let (Some(old), Some(new)) = (branches(left, edition), branches(right, edition)) else {
        return false;
    };
    let same = |a: &[u8], b: &[u8]| match (a[0], b[0]) {
        (b'{', b'{') => same_code(inside(a), inside(b), edition, rebound),
        (b'{', _) | (_, b'{') => false,
        _ => same_code(a, b, edition, rebound),
    };
    left[0] == right[0]
        && old.len() == new.len()
        && old.iter().zip(&new).all(|(a, b)| {
            a.2 == b.2
                && list(a.0, edition) == list(b.0, edition)
                && (tokens(a.1, edition).eq(tokens(b.1, edition)) || same(a.1, b.1))
        })
}

/// The tokens of a macro definition. Two marks can touch or stand apart, except in the input of another macro.
fn definition(source: &[u8], edition: Edition, rebound: Rebound) -> Vec<(Kind, &[u8], bool)> {
    let mut exact = vec![false];
    let mut found: Vec<(Kind, &[u8], bool)> = Vec::new();
    for (kind, text, joint) in tokens(source, edition) {
        match text {
            b"(" | b"[" | b"{" => {
                let call = match found.as_slice() {
                    [.., (_, b":", _), (Kind::Ident | Kind::RawIdent, ..), (_, b"!", _)] => true,
                    [.., (Kind::Ident | Kind::RawIdent, name, _), (_, b"!", _)] => !rebound.standard_call(name),
                    _ => false,
                };
                exact.push(call || exact.last() == Some(&true));
            }
            b")" | b"]" | b"}" => {
                exact.pop();
            }
            _ => {}
        }
        found.push((kind, text, joint && exact.last() == Some(&true)));
    }
    found
}

/// The tokens of a list without the commas in front of a closing delimiter.
fn list(source: &[u8], edition: Edition) -> Vec<&[u8]> {
    let mut found: Vec<&[u8]> = Vec::new();
    for (_, text, _) in tokens(source, edition) {
        if matches!(text, b")" | b"]") && found.last() == Some(&b",".as_slice()) {
            found.pop();
        }
        found.push(text);
    }
    found
}

/// The attributes of the imports up to the next other group, in one order. The tree check tests each binding.
fn import_groups<'a>(
    first: (&'a [u8], Reader<'a>),
    groups: &mut Peekable<impl Iterator<Item = Group<'a>>>,
    tree: &'a SyntaxTree<'_>,
) -> Vec<Vec<(&'a [u8], bool)>> {
    let edition = tree.edition();
    let following = from_fn(|| groups.next_if(|(_, import, _)| *import));
    let mut keys: Vec<Vec<_>> = once(first)
        .chain(following.map(|(at, _, reader)| (&tree.source()[at], reader)))
        .map(|(group, reader)| match reader {
            Reader::List => list(group, edition).into_iter().map(|text| (text, false)).collect(),
            _ => tokens(group, edition).map(|(_, text, joint)| (text, joint)).collect(),
        })
        .collect();
    keys.sort_unstable();
    keys
}

fn attributed_import(node: SyntaxNode<'_>, source: &[u8]) -> bool {
    let mut attributed = false;
    for child in node.children() {
        match child {
            Element::Node(a) if a.kind() == NodeKind::Attribute => attributed = true,
            Element::Node(v) if v.kind() == NodeKind::Visibility => {}
            Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            Element::Token(Kind::Keyword, r) => {
                let crates =
                    source[r.clone()] == *b"extern" && source[r.end..].trim_ascii_start().starts_with(b"crate");
                return attributed && (crates || source[r] == *b"use");
            }
            _ => break,
        }
    }
    false
}

/// A path without white space and comments.
fn plain(path: &[u8]) -> Vec<u8> {
    let words = lex(path, Edition::E2021).filter(|t| !trivia(t.kind));
    words.flat_map(|t| &path[t.range]).copied().collect()
}

/// The macro that reads the token tree among the children of a node.
fn reader<'a>(node: SyntaxNode<'a>, rebound: Rebound) -> Reader<'a> {
    let path = node.child_nodes().find(|n| n.kind() == NodeKind::Path);
    match (node.kind(), path) {
        (NodeKind::Attribute, Some(_)) if !attribute(node, rebound) => Reader::List,
        (NodeKind::Item, None) => Reader::Definition,
        (NodeKind::Attribute, _) => Reader::Exact,
        (_, Some(p)) if rebound.standard_call(&plain(p.text())) => {
            let name = p.text().rsplit(|b| !b.is_ascii_alphanumeric() && *b != b'_').next();
            Reader::Rust(name.unwrap_or_default())
        }
        (_, Some(p)) if !rebound.select && p.text().ends_with(b"cfg_select") => Reader::Select,
        _ => Reader::Exact,
    }
}

fn groups<'a>(tree: &'a SyntaxTree<'_>, rebound: Rebound) -> Vec<Group<'a>> {
    let mut end = 0;
    let mut import_end = 0;
    let mut groups = Vec::new();
    let mut readers = BTreeMap::new();
    let mut operands = BTreeMap::new();
    for node in tree.root().descendants() {
        if node.range().start < end {
            continue;
        }
        if node.kind() == NodeKind::Attribute
            && let Some(last) = operands.remove(&node.range().start)
        {
            groups.push((node.range().start..last, false, Reader::Exact));
            end = last;
            continue;
        }
        if node.kind() != NodeKind::TokenTree {
            let mut trees = node
                .child_nodes()
                .filter(|n| n.kind() == NodeKind::TokenTree)
                .map(SyntaxNode::range);
            if let Some(first) = trees.next() {
                // `macro name(matcher) { body }` has two groups.
                let last = trees.last().unwrap_or_else(|| first.clone());
                readers.insert(first.start, (reader(node, rebound), last.end));
            }
        }
        let observed = match node.kind() {
            NodeKind::TokenTree => true,
            NodeKind::File => direct(node, rebound),
            NodeKind::Item => {
                let front = |e: &Element<'_>| match e {
                    Element::Token(kind, _) => {
                        matches!(kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_))
                    }
                    Element::Node(n) => n.kind() == NodeKind::Attribute,
                };
                let outer = node
                    .children()
                    .take_while(front)
                    .filter(|e| matches!(e, Element::Node(_)))
                    .count();
                let mut nodes = node.child_nodes();
                nodes.by_ref().take(outer).any(|n| attribute(n, rebound))
                    || nodes.any(|n| inner(n) && attribute(n, rebound) || function_body(n, rebound))
            }
            _ => fragment(node, rebound),
        };
        if node.kind() == NodeKind::Item && attributed_import(node, tree.source()) {
            import_end = node.range().end;
        }
        if !observed {
            operands.extend(attributed(node, rebound));
            continue;
        }
        end = node.range().end;
        let import = node.range().start < import_end;
        // No macro reads the list of a free derive. Compare the item around that attribute.
        let start = node.range().start;
        match free_derive(node, rebound) {
            Some(close) => {
                let derive = node
                    .child_nodes()
                    .find(|n| n.range().contains(&close))
                    .expect("an attribute holds the list");
                groups.push((start..derive.range().start, import, Reader::Exact));
                groups.push((derive.range(), import, Reader::List));
                groups.push((derive.range().end..end, import, Reader::Exact));
            }
            None if node.kind() == NodeKind::TokenTree => {
                let (reader, last) = readers.remove(&start).unwrap_or((Reader::Exact, end));
                end = last;
                groups.push((start..end, import, reader));
            }
            None => groups.push((start..end, import, Reader::Exact)),
        }
    }
    groups
}

fn trivia(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Whitespace | Kind::BlockComment(Doc::None) | Kind::LineComment(Doc::None)
    )
}

fn tokens(source: &[u8], edition: Edition) -> impl Iterator<Item = (Kind, &[u8], bool)> {
    let mut tokens = lex(source, edition).filter(|t| !trivia(t.kind)).peekable();
    // No operator contains a comma, a semicolon or a question mark, so no macro has a use for the space behind it.
    let punctuation = |kind| matches!(kind, Kind::Punct(b) if !matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'_' | b',' | b';' | b'?'));
    from_fn(move || {
        let t = tokens.next()?;
        let joint = punctuation(t.kind)
            && tokens.peek().is_some_and(|n| {
                t.range.end == n.range.start
                    && (punctuation(n.kind) || matches!(n.kind, Kind::Lifetime | Kind::RawLifetime))
            });
        Some((t.kind, &source[t.range], joint))
    })
}

fn direct(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
    node.children()
        .any(|e| matches!(e, Element::Node(n) if attribute(n, rebound)))
}

fn inner(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Attribute
        && node
            .children()
            .any(|e| matches!(e, Element::Token(Kind::Punct(b'!'), _)))
}

/// An inner attribute at the start of a function body can observe the signature too.
fn function_body(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
    if node.kind() != NodeKind::Block {
        return false;
    }
    for child in node.children() {
        match child {
            Element::Node(n) if n.kind() == NodeKind::Attribute => {
                if inner(n) && attribute(n, rebound) {
                    return true;
                }
            }
            Element::Token(Kind::Punct(b'{') | Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            _ => break,
        }
    }
    false
}

/// Does a macro read this complete node?
fn fragment(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
    match node.kind() {
        NodeKind::Parameter | NodeKind::Field => direct(node, rebound),
        NodeKind::Statement => {
            let value = node.child_nodes().find(|n| n.kind() != NodeKind::Attribute);
            node.text().starts_with(b"#")
                && direct(node, rebound)
                && value.is_none_or(|n| first_operand(n).range() == n.range())
        }
        // An attribute in front of a call or a field belongs to the complete chain.
        NodeKind::Postfix if node.text().starts_with(b"#") => {
            let mut first = node;
            while let Some(inner) = first.child_nodes().next().filter(|c| c.kind() == NodeKind::Postfix) {
                first = inner;
            }
            direct(first, rebound)
        }
        NodeKind::Expression if node.text().starts_with(b"match") => node
            .children()
            .any(|e| matches!(e, Element::Node(n) if inner(n) && attribute(n, rebound))),
        _ => false,
    }
}

/// An attribute in front of an operator belongs to the first operand.
fn first_operand(node: SyntaxNode<'_>) -> SyntaxNode<'_> {
    let mut first = node;
    while matches!(first.kind(), NodeKind::Binary | NodeKind::Range)
        && let Some(inner) = first
            .child_nodes()
            .next()
            .filter(|n| n.range().start == first.range().start)
    {
        first = inner;
    }
    first
}

/// The expressions inside a node with an attribute that a macro can read: the start of the attributes and the end of the
/// expression. A macro reads only this part of the node. No macro reads a match arm by its attribute.
fn attributed(node: SyntaxNode<'_>, rebound: Rebound) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut children = node
        .children()
        .filter(|e| !matches!(e, Element::Token(k, _) if trivia(*k)))
        .peekable();
    let outer = |e: &Element<'_>| matches!(e, Element::Node(n) if n.kind() == NodeKind::Attribute && !inner(*n));
    while let Some(e) = children.next() {
        let Element::Node(first) = e else { continue };
        if !outer(&e) {
            continue;
        }
        let mut read = attribute(first, rebound);
        while let Some(Element::Node(n)) = children.next_if(outer) {
            read |= attribute(n, rebound);
        }
        let label = |e: &Element<'_>| {
            matches!(
                e,
                Element::Token(Kind::Lifetime | Kind::RawLifetime | Kind::Punct(b':'), _)
            )
        };
        while children.next_if(label).is_some() {}
        let end = match children.next() {
            Some(Element::Node(n)) if n.kind() == NodeKind::Pattern => continue,
            Some(Element::Node(n)) => first_operand(n).range().end,
            // A field, or a parameter of a function type: its name, and a value or a type.
            Some(Element::Token(_, name)) => {
                let field = |e: &Element<'_>| !matches!(e, Element::Token(Kind::Punct(b',' | b'}' | b')'), _));
                let value = from_fn(|| children.next_if(field)).last();
                value.map_or(name.end, |e| match e {
                    Element::Node(n) => n.range().end,
                    Element::Token(_, r) => r.end,
                })
            }
            None => continue,
        };
        if read {
            found.push((first.range().start, end));
        }
    }
    found
}

/// The first attribute of an item that a macro can read, when it is a derive and the file binds `derive` to no other
/// macro. No macro reads its list: the compiler removes it before the derives and the later attributes receive the
/// item. Returns the offset of its closing parenthesis.
fn free_derive(item: SyntaxNode<'_>, rebound: Rebound) -> Option<usize> {
    if rebound.derive || item.kind() != NodeKind::Item {
        return None;
    }
    let derive = item.child_nodes().find(|&n| attribute(n, rebound))?;
    let mut parts = derive.child_nodes();
    let (path, args) = (parts.next()?, parts.next()?);
    (path.text() == b"derive" && args.kind() == NodeKind::TokenTree && args.text().starts_with(b"("))
        .then(|| args.range().end - 1)
}

/// The macros of the standard prelude that the items of a file bind to other macros.
fn bindings(root: SyntaxNode<'_>, source: &[u8], edition: Edition) -> Rebound {
    let mut found = Rebound::default();
    for item in root.descendants().filter(|n| n.kind() == NodeKind::Item) {
        let mut words = item.children().filter_map(|c| match c {
            Element::Token(Kind::Keyword | Kind::Ident, r) => Some(r),
            _ => None,
        });
        let Some(head) = words.next() else { continue };
        if &source[head.clone()] == b"macro_rules" {
            if let Some(name) = words.next() {
                found.bind(&source[name]);
            }
        } else if &source[head.clone()] == b"use" {
            let tree = source[head.end..item.range().end].trim_ascii_start();
            found.import(tree, edition);
        }
    }
    found
}

fn attribute(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
    if node.kind() != NodeKind::Attribute || !node.text().starts_with(b"#") {
        return false;
    }
    let mut children = node.children();
    let Some(path) = children.find_map(|e| match e {
        Element::Node(p) if p.kind() == NodeKind::Path => Some(p),
        _ => None,
    }) else {
        return true;
    };
    if path.text() != b"cfg_attr" {
        // The standard attribute takes no argument.
        let standard = !rebound.test
            && standard_test(path.text())
            && children.all(|e| matches!(e, Element::Token(kind, _) if kind == Kind::Punct(b']') || trivia(kind)));
        return !(standard || inert(path.text()));
    }
    let Some(args) = children.find_map(|e| match e {
        Element::Node(n) if n.kind() == NodeKind::TokenTree => Some(n),
        _ => None,
    }) else {
        return true;
    };
    let start = args.range().start;
    let mut target = false;
    for child in args.children() {
        match child {
            Element::Token(Kind::Punct(b','), _) => target = true,
            Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            Element::Token(Kind::Punct(b')'), _) => break,
            Element::Token(Kind::Ident | Kind::Keyword, r) if target => {
                let path = args.text()[r.start - start..].split(|b| !b.is_ascii_alphanumeric() && !b"_:".contains(b));
                if !path.take(1).all(inert) {
                    return true;
                }
                target = false;
            }
            _ if target => return true,
            _ => {}
        }
    }
    false
}
