//! The rows of a layout that take the place of rows of the source, for an editor.

use crate::guard;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::ops::Range;
use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode, SyntaxTree, parse};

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
    let (parts, same) = parts(source, layout, item_rows(tree.root()));
    let [old, new] = parts.map(|text| guard::rows(&parse(&text, tree.edition())));
    let places: BTreeMap<_, _> = new.into_iter().collect();
    let cuts = old
        .into_iter()
        .filter_map(|(above, row)| Some((row, *places.get(&above)?)));
    // Each cut of the parts is two in the complete texts: in front of the items that are not in the parts and behind them.
    let (mut same, mut left_out) = (same.into_iter().peekable(), 0);
    let cuts = cuts.flat_map(|(old, new)| {
        let front = (old + left_out, new + left_out);
        let is_cut = same
            .peek()
            .is_none_or(|[old, new]| front.0 < old.start || front == (old.start, new.start));
        while let Some([item, _]) = same.next_if(|[item, _]| item.start <= old + left_out) {
            left_out += item.len();
        }
        let behind = (old + left_out, new + left_out);
        [if is_cut { front } else { behind }, behind]
    });
    let mut start = (0, 0);
    let mut edits: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for end in cuts.chain([(source.len(), layout.len())]) {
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
            let place = |from: usize, to: usize| from + front..to - back;
            let (old, new) = (place(from.0, to.0), place(from.1, to.1));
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

/// The rows of each item up to the next item in the same body: in the body of a node, and in each module, implementation,
/// trait and foreign block there, which the parser nests at most 255 deep. The last item of a body has none, so no body
/// becomes empty without it. Items that share a row count as one. So do imports, external crates and modules in other
/// files, because one list holds them.
pub(crate) fn item_rows(node: SyntaxNode<'_>) -> Vec<Range<usize>> {
    let (source, mut found) = (node.source(), Vec::new());
    let (mut starts, mut was_listed) = (Vec::new(), false);
    for item in node.child_nodes().filter(|n| n.kind() == NodeKind::Item) {
        found.extend(item_rows(item));
        let at = item.range();
        let last_row = source[..at.start].iter().rposition(|b| *b == b'\n');
        let start = last_row.map_or(0, |end| end + 1);
        let word = |e| matches!(e, Element::Token(Kind::Keyword, at) if matches!(&source[at.clone()], b"use" | b"crate" | b"mod"));
        let is_listed = source[at.end - 1] == b';' && item.children().any(word);
        if source[start..at.start].trim_ascii().is_empty() && !(was_listed && is_listed) {
            starts.push(start);
        }
        was_listed = is_listed;
    }
    found.extend(starts.windows(2).map(|pair| pair[0]..pair[1]));
    found
}

/// The items that one row of a layout can start. With more of them, the search finds no more equal items.
const NEAR: usize = 8;

/// The source and its layout without the items that have the same rows in both, and the places of these items. The body
/// around an item stays, so each text is a file.
pub(crate) fn parts(
    source: &[u8],
    layout: &[u8],
    mut items: Vec<Range<usize>>,
) -> ([Vec<u8>; 2], Vec<[Range<usize>; 2]>) {
    items.sort_unstable_by_key(|item| item.start);
    let (mut items, mut same, mut at) = (&items[..], Vec::<[Range<usize>; 2]>::new(), 0);
    while let Some(row) = rows(&layout[at..]).next() {
        let near = &items[..items.len().min(NEAR)];
        let first = near.iter().position(|item| source[item.clone()].starts_with(row));
        let is_same = |item: &&Range<usize>| layout[at..].starts_with(&source[(*item).clone()]);
        if let Some(item) = first.and_then(|first| near[first..].iter().find(is_same)) {
            let end = at + item.len();
            same.push([item.clone(), at..end]);
            at = end;
            items = &items[items.partition_point(|next| next.start < item.end)..];
        } else {
            // An item with this first row has another layout.
            items = &items[first.map_or(0, |first| first + 1)..];
            at += row.len();
        }
    }
    let part = |i: usize, text: &[u8]| {
        let (mut part, mut at) = (Vec::new(), 0);
        for item in same.iter().map(|item| &item[i]) {
            part.extend_from_slice(&text[at..item.start]);
            at = item.end;
        }
        part.extend_from_slice(&text[at..]);
        part
    };
    ([part(0, source), part(1, layout)], same)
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
