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
    let ([source, layout], left_out) = parts(tree.source(), layout, &neighbors(tree.root()));
    let rows_of = |text| guard::rows(&parse(text, tree.edition())).into_iter();
    let places: BTreeMap<_, _> = rows_of(&layout).collect();
    let cuts = rows_of(&source).filter_map(|(above, row)| Some((row, *places.get(&above)?)));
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
            let place = |from: usize, to: usize| left_out + from + front..left_out + to - back;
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

/// Two items next to each other in one body, each as complete rows.
pub(crate) type Neighbors = [Range<usize>; 2];

/// The neighbors in the body of a node, and in each module, implementation, trait and foreign block there, which the
/// parser nests at most 255 deep. Items that share a row count as one. So do imports, external crates and modules in other
/// files, because one list holds them.
pub(crate) fn neighbors(node: SyntaxNode<'_>) -> Vec<Neighbors> {
    let (source, mut found) = (node.source(), Vec::new());
    let mut items: Vec<Range<usize>> = Vec::new();
    // Does the last item end its row, and is it in a list?
    let mut last = (true, false);
    for item in node.child_nodes().filter(|n| n.kind() == NodeKind::Item) {
        found.extend(neighbors(item));
        let at = item.range();
        let start = source[..at.start]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |row| row + 1);
        let end = source[at.end..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(source.len(), |row| at.end + row + 1);
        let word = |e| matches!(e, Element::Token(Kind::Keyword, at) if matches!(&source[at.clone()], b"use" | b"crate" | b"mod"));
        let is_listed = source[at.end - 1] == b';' && item.children().any(word);
        let has_rows = last.0 && source[start..at.start].trim_ascii().is_empty();
        match items.last_mut() {
            Some(item) if !has_rows || last.1 && is_listed => item.end = end,
            _ if has_rows => items.push(start..end),
            _ => {}
        }
        last = (source[at.end..end].trim_ascii().is_empty(), is_listed);
    }
    if !last.0 {
        items.pop();
    }
    found.extend(items.windows(2).map(|pair| [pair[0].clone(), pair[1].clone()]));
    found
}

/// The source and its layout without the items in front of the changed rows and behind them, and the number of the bytes
/// that are not there in front. The body around these rows stays, so each text is a file.
pub(crate) fn parts(source: &[u8], layout: &[u8], neighbors: &[Neighbors]) -> ([Vec<u8>; 2], usize) {
    let front = equal(rows(source).zip(rows(layout)));
    let back = equal(rows(&source[front..]).rev().zip(rows(&layout[front..]).rev()));
    let mut cuts: Vec<_> = neighbors
        .iter()
        .filter_map(|[item, next]| {
            let from_end = |at: usize| at + layout.len() - source.len();
            if next.start <= front {
                Some([item.start..next.start, item.start..next.start])
            } else if item.end >= source.len() - back {
                Some([item.end..next.end, from_end(item.end)..from_end(next.end)])
            } else {
                None
            }
        })
        .collect();
    cuts.sort_unstable_by_key(|[cut, _]| cut.start);
    let mut left_out = 0;
    let mut part = |i: usize, text: &[u8]| {
        let (mut part, mut at) = (Vec::new(), 0);
        for cut in cuts.iter().map(|cut| &cut[i]) {
            // An item without its place here stands in another one that is not there.
            part.extend_from_slice(text.get(at..cut.start).unwrap_or_default());
            at = at.max(cut.end);
            if at <= front {
                left_out = at - part.len();
            }
        }
        part.extend_from_slice(&text[at..]);
        part
    };
    ([part(0, source), part(1, layout)], left_out)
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
