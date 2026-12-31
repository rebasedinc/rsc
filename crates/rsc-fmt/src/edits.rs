//! The rows of a layout that take the place of rows of the source, for an editor.

use crate::guard;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::cmp::Ordering::{Equal, Greater, Less};
use core::ops::Range;
use rsc_syntax::{Edition, Element, Kind, NodeKind, SyntaxNode, SyntaxTree, parse};

/// The edits that give the code of `range` its layout. Each edit holds rows of `tree` and the rows of `layout` that take
/// their place, in the order of the source.
///
/// `layout` is the text of [`format()`](crate::format) or of rustfmt for the same source. An edit formats complete items,
/// statements, fields and match arms, so it can start in front of `range` and end behind it. Each edit keeps the program
/// and its comments without the others: two of these units change together when the layout moves something from one to the
/// other. The edits of the complete source give the complete layout.
#[must_use]
pub fn edits(tree: &SyntaxTree<'_>, layout: &[u8], range: Range<usize>) -> Vec<(Range<usize>, Range<usize>)> {
    let (source, edition) = (tree.source(), tree.edition());
    let ([old, new], same) = parts(source, layout, item_rows(tree.root()));
    // The rows of an item can also stand in a string or in the input of a macro, so an item can have a wrong pair.
    let cuts = cuts([&old, &new], &same, edition).or_else(|| cuts([source, layout], &[], edition));
    let mut start = (0, 0);
    let mut edits: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for end in cuts.into_iter().flatten().chain([(source.len(), layout.len())]) {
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

/// The places in a source and in its layout with the same program and comments in front of them. `parts` are both texts
/// without the `left_out` items. Nothing comes back when a place is in front of such an item in only one of the texts.
fn cuts(parts: [&[u8]; 2], left_out: &[[Range<usize>; 2]], edition: Edition) -> Option<Vec<(usize, usize)>> {
    let [old, new] = parts.map(|text| guard::rows(&parse(text, edition)));
    let places: BTreeMap<_, _> = new.into_iter().collect();
    let (mut items, mut above, mut cuts) = (left_out.iter().peekable(), 0, Vec::new());
    for (front, row) in old {
        let Some(place) = places.get(&front) else {
            continue;
        };
        // A cut of the parts at a left out item is two in the complete texts: in front of the item and behind it.
        while let Some([old, new]) = items.peek() {
            let cut = (row + above, place + above);
            match (cut.0.cmp(&old.start), cut.1.cmp(&new.start)) {
                (Less, Less) => break,
                (Equal, Equal) => cuts.push(cut),
                (Greater, Greater) => {}
                _ => return None,
            }
            above += old.len();
            items.next();
        }
        cuts.push((row + above, place + above));
    }
    Some(cuts)
}

/// The rows of each item up to the next item in the same body: in the body of a node, and in each module, implementation,
/// trait and foreign block there, which the parser nests at most 255 deep. The last item of a body has none, so no body
/// becomes empty without it. Items that share a row count as one. So do imports, external crates and modules in other
/// files, because one list holds them.
pub(crate) fn item_rows(node: SyntaxNode<'_>) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    collect(node, &mut rows);
    rows
}

fn collect(node: SyntaxNode<'_>, rows: &mut Vec<Range<usize>>) {
    let source = node.source();
    let (mut previous, mut was_listed) = (None, false);
    for item in node.child_nodes().filter(|n| n.kind() == NodeKind::Item) {
        collect(item, rows);
        let at = item.range();
        let last_row = source[..at.start].iter().rposition(|b| *b == b'\n');
        let start = last_row.map_or(0, |end| end + 1);
        let word = |e| matches!(e, Element::Token(Kind::Keyword, at) if matches!(&source[at.clone()], b"use" | b"crate" | b"mod"));
        let is_listed = source[at.end - 1] == b';' && item.children().any(word);
        if source[start..at.start].trim_ascii().is_empty()
            && !(was_listed && is_listed)
            && let Some(before) = previous.replace(start)
        {
            rows.push(before..start);
        }
        was_listed = is_listed;
    }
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
