//! The last check of a layout: it holds the program, the input of each macro and the comments of its source.
//! The check shares no code with the layout rules, except the list of macros that read only Rust.

mod macros;
#[cfg(test)]
mod tests;
mod tree;

use alloc::vec::Vec;
use core::hash::Hasher;
use core::ops::Range;
use rsc_syntax::{Doc, Kind, SyntaxTree};
use tree::Digest;

/// The source of the first element that a layout changes, or nothing when `after` holds everything of `before`.
pub(crate) fn difference(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>) -> Option<Range<usize>> {
    tree::difference(before, after)
        .or_else(|| macros::difference(before, after))
        .or_else(|| lost_comment(before, after))
}

/// Documentation is an attribute, so the structure of a tree holds it.
fn is_comment(kind: Kind) -> bool {
    matches!(kind, Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None))
}

/// A digest of the words of a comment. The margin of a block comment can change, so the space does not count.
fn words(comment: &[u8]) -> u64 {
    let margin = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'/' | b'*');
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
