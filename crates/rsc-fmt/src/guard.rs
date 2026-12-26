//! The last check of a layout: it holds the program, the input of each macro and the comments of its source.
//! The check shares no code with the layout rules, except the list of macros that read only Rust.

mod macros;
#[cfg(test)]
mod tests;
mod tree;

use crate::text::LEXED_AS;
use alloc::vec::Vec;
use core::hash::Hasher;
use core::ops::Range;
use rsc_syntax::{Doc, Edition, Element, Kind, NodeKind, SyntaxTree, lex};
use tree::Digest;

/// The source of the first element that a layout changes, or nothing when `after` holds everything of `before`.
pub(crate) fn difference(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>) -> Option<Range<usize>> {
    tree::difference(before, after)
        .or_else(|| macros::difference(before, after))
        .or_else(|| lost_comment(before, after))
}

/// Do two texts have the same tokens in any order?
pub(crate) fn same_tokens(before: &[u8], after: &[u8], edition: Edition) -> bool {
    let sum = |text: &[u8]| {
        let tokens = lex(text, edition).filter(|t| t.kind != Kind::Whitespace);
        tokens.fold((0_usize, 0_u64), |(count, sum), token| {
            let mut digest = Digest::default();
            digest.write(&text[token.range]);
            (count + 1, sum.wrapping_add(digest.finish()))
        })
    };
    sum(before) == sum(after)
}

/// Does Markdown show the same text for adjacent rows of documentation?
pub(crate) fn same_documentation(before: &[u8], after: &[u8]) -> bool {
    let [before, after] = [before, after].map(|text| {
        let tokens = lex(text, LEXED_AS).filter(|token| token.kind != Kind::Whitespace);
        let rows: Vec<_> = tokens.flat_map(|token| tree::doc_rows(&text[token.range])).collect();
        tree::shown(&rows)
    });
    before == after
}

/// Documentation is an attribute, so the structure of a tree holds it.
fn is_comment(kind: Kind) -> bool {
    matches!(kind, Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None))
}

/// A digest of the words of a comment. The space and the marks in front of a row can change, so they do not count.
pub(crate) fn words(comment: &[u8]) -> u64 {
    let margin = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'/' | b'*' | b'>');
    let words = comment.split(margin).filter(|word| !word.is_empty());
    words.fold(0, |sum, word| {
        let mut digest = Digest::default();
        digest.write(word);
        sum.wrapping_add(digest.finish())
    })
}

/// The comments of a tree, each with a digest of its words. A list can put a comment behind another item, so the caller
/// does not compare the order.
fn comments<'a>(tree: &'a SyntaxTree<'_>) -> impl Iterator<Item = (Range<usize>, u64)> + 'a {
    let comments = tree.root().tokens().filter(|(kind, _)| is_comment(*kind));
    comments.map(|(_, range)| (range.clone(), words(&tree.source()[range])))
}

/// The start of each row in front of a unit or a comment above it. With it comes a digest of all elements and comments
/// in front of the row, in any order, and a digest of the brackets that are open there.
pub(crate) fn rows(tree: &SyntaxTree<'_>) -> Vec<((u64, u64), usize)> {
    // An import behind another one is a unit, but both are one element.
    let (mut front, mut elements) = (0_u64, Vec::new());
    let mut units = units(tree).into_iter().peekable();
    tree::elements(tree, &mut |at, digest| {
        while units.next_if(|unit| *unit < at.start).is_some() {}
        elements.extend(units.next_if(|unit| *unit == at.start).map(|unit| (unit, front)));
        front = front.wrapping_add(digest);
    });
    let mut elements = elements.into_iter().peekable();
    let (mut comments, mut open, mut row) = (0_u64, Vec::<u64>::new(), Some(0));
    let (mut rows, mut above) = (Vec::new(), Vec::new());
    for (kind, at) in tree.root().tokens() {
        let text = &tree.source()[at.clone()];
        if kind == Kind::Whitespace {
            let end = text.iter().rposition(|b| *b == b'\n');
            row = end.map_or(row, |end| Some(at.start + end + 1));
            continue;
        }
        above.extend(row.take().map(|row| (comments, row)));
        if is_comment(kind) {
            comments = comments.wrapping_add(words(text));
            continue;
        }
        let brackets = open.last().copied().unwrap_or_default();
        if let Some((_, front)) = elements.next_if(|(unit, _)| *unit == at.start) {
            rows.extend(
                above
                    .iter()
                    .map(|(comments, row)| ((front.wrapping_add(*comments), brackets), *row)),
            );
        }
        above.clear();
        match kind {
            Kind::Punct(mark @ (b'(' | b'[' | b'{')) => open.push(brackets.wrapping_mul(31).wrapping_add(mark.into())),
            Kind::Punct(b')' | b']' | b'}') => _ = open.pop(),
            _ => {}
        }
    }
    // The row behind a comment without words, such as a row of slashes, is no place for a cut.
    rows.dedup_by_key(|(front, _)| *front);
    rows
}

/// The start of each item, statement, field and match arm, and of the brace that closes a list of them.
fn units(tree: &SyntaxTree<'_>) -> Vec<usize> {
    let mut units = Vec::new();
    for node in tree.root().descendants() {
        let (kind, is_match) = (node.kind(), tree::match_expression(node));
        if matches!(kind, NodeKind::Item | NodeKind::Statement | NodeKind::Field) {
            units.push(node.range().start);
        }
        if is_match || matches!(kind, NodeKind::Item | NodeKind::Block | NodeKind::Field) {
            units.extend(node.children().filter_map(|child| match child {
                Element::Token(Kind::Punct(b'}'), at) => Some(at.start),
                Element::Node(arm) if is_match && matches!(arm.kind(), NodeKind::Attribute | NodeKind::Pattern) => {
                    Some(arm.range().start)
                }
                _ => None,
            }));
        }
    }
    units.sort_unstable();
    units
}

/// The first comment that `after` does not hold.
fn lost_comment(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>) -> Option<Range<usize>> {
    let all = |tree| comments(tree).fold(0_u64, |sum, (_, words)| sum.wrapping_add(words));
    if all(before) == all(after) {
        return None;
    }
    let mut kept: Vec<u64> = comments(after).map(|(_, words)| words).collect();
    kept.sort_unstable();
    let lost = comments(before).find(|(_, words)| kept.binary_search(words).is_err());
    Some(lost.map_or_else(|| 0..before.source().len(), |(at, _)| at))
}
