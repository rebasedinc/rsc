//! The rows of a layout that take the place of rows of the source, for an editor.

use crate::{guard, stable};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::ops::Range;
use rsc_syntax::{SyntaxTree, parse};

/// The edits that give the code of `range` its layout. Each edit holds rows of `tree` and the rows of `layout` that take
/// their place, in the order of the source.
///
/// `layout` is the text of [`format()`](crate::format) or of rustfmt for the same source. An edit formats complete items,
/// statements, fields and match arms, so it can start in front of `range` and end behind it. Each edit keeps the program
/// and its comments without the others: two of these units change together when the layout moves something from one to the
/// other. The edits of the complete source give the complete layout.
#[must_use]
pub fn edits(tree: &SyntaxTree<'_>, layout: &[u8], range: Range<usize>) -> Vec<(Range<usize>, Range<usize>)> {
    let source = tree.source();
    let (from, stop) = changed(tree, layout);
    let mut start = (from, from);
    let rows_of = |text| guard::rows(&parse(text, tree.edition())).into_iter();
    let places: BTreeMap<_, _> = rows_of(&layout[from..stop.1]).collect();
    let cuts = rows_of(&source[from..stop.0]).filter_map(|(front, row)| Some((from + row, from + places.get(&front)?)));
    let mut edits: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for end in cuts.chain([stop]) {
        // Two digests can be equal by accident. Then the rows of the layout are not in order.
        let Some(new) = layout.get(start.1..end.1) else {
            continue;
        };
        // The blank rows behind the code change alone.
        let middle = (start.0 + code(&source[start.0..end.0]), start.1 + code(new));
        for (from, to) in [(start, middle), (middle, end)] {
            let (old, new) = (&source[from.0..to.0], &layout[from.1..to.1]);
            let front = equal(rows(old).zip(rows(new)));
            let back = equal(rows(&old[front..]).rev().zip(rows(&new[front..]).rev()));
            let (old, new) = (from.0 + front..to.0 - back, from.1 + front..to.1 - back);
            // A cursor and an added row have no bytes. They count as one, so an added row belongs to the row behind it.
            let touches = range.start < old.end.max(old.start + 1) && old.start < range.end.max(range.start + 1);
            if old.is_empty() && new.is_empty() || !touches {
                continue;
            }
            match edits.last_mut() {
                Some((above, layout)) if above.end == old.start && layout.end == new.start => {
                    (above.end, layout.end) = (old.end, new.end);
                }
                _ => edits.push((old, new)),
            }
        }
        start = end;
    }
    edits
}

/// The place of the items with a changed row: their start, which is the same in both texts, and their end in each one.
/// It also holds the next item, which ends the last edit, and the imports in front, because a changed import can join one.
fn changed(tree: &SyntaxTree<'_>, layout: &[u8]) -> (usize, (usize, usize)) {
    let source = tree.source();
    let front = equal(rows(source).zip(rows(layout)));
    let back = equal(rows(&source[front..]).rev().zip(rows(&layout[front..]).rev()));
    let (mut start, mut end) = (0, source.len());
    for item in tree.root().child_nodes() {
        let at = item.range();
        if at.end <= front && stable::movable(item, source).is_none() {
            start = at.end;
        } else if at.start >= source.len() - back {
            end = at.end;
            break;
        }
    }
    (start, (end, layout.len() - (source.len() - end)))
}

fn rows(text: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    text.split_inclusive(|b| *b == b'\n')
}

/// The bytes in front of the blank rows at the end of a text.
fn code(text: &[u8]) -> usize {
    let end = text.trim_ascii_end().len();
    let row = text[end..].iter().position(|b| *b == b'\n');
    row.map_or(text.len(), |row| end + row + 1)
}

/// The bytes of the first rows that are equal in each pair.
fn equal<'a>(pairs: impl Iterator<Item = (&'a [u8], &'a [u8])>) -> usize {
    pairs.take_while(|(a, b)| a == b).map(|(a, _)| a.len()).sum()
}
