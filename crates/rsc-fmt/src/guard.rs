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

/// The comments of a tree, each with a digest of its words. The margin of a block comment can change, and a list can put
/// a comment behind another item, so the caller compares neither the space nor the order. Documentation is an attribute,
/// so the other two comparisons read it.
fn comments<'a>(tree: &'a SyntaxTree<'_>) -> impl Iterator<Item = (Range<usize>, u64)> + 'a {
    let comment = |(kind, _): &(Kind, _)| matches!(kind, Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None));
    tree.root().tokens().filter(comment).map(|(_, range)| {
        let margin = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'/' | b'*');
        let words = tree.source()[range.clone()]
            .split(margin)
            .filter(|word| !word.is_empty());
        let sum = words.fold(0_u64, |sum, word| {
            let mut digest = Digest::default();
            digest.write(word);
            sum.wrapping_add(digest.finish())
        });
        (range, sum)
    })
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
