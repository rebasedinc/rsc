//! The layout that is its own layout. An item without one keeps its source.

use crate::{edits, guard};
use alloc::{collections::BTreeSet, vec::Vec};
use core::ops::Range;
use rsc_syntax::ast::Ast;
use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode, SyntaxTree, lex, parse};

/// The passes behind the first one that a layout can need. Some rules read the line breaks of their input.
const MORE_PASSES: usize = 7;

/// The passes behind the first one for a source with defective layouts. Each item that keeps its source needs one to three.
const MOST_PASSES: usize = 64;

/// The reason why a source or one of its items has no layout. A row counts from 0, and a `\r\n` source has the same
/// rows as its plain text.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Stop {
    /// A pass has no layout for the source.
    Source,
    /// The item of this row nests too deep, or it needs too many layouts.
    Over(usize),
    /// The layout of this row still changes in the last pass.
    Unstable(usize),
    /// The layout does not hold the program of this row.
    Changed(usize),
}

/// The layout that `pass` leaves unchanged and that holds the program of its source. An item without such a layout keeps
/// its source, and its reason comes back. `pass` has nothing for a source without a layout. With a text, it gives the start
/// of each item that is [`Stop::Over`], and what the layout of an item takes from the other items.
pub(crate) fn stable<F: PartialEq>(
    tree: SyntaxTree<'_>,
    pass: impl Fn(Ast<'_>) -> Option<(Vec<u8>, BTreeSet<u32>, F)>,
) -> Result<(Vec<u8>, Vec<Stop>), Stop> {
    let (source, edition) = (tree.source(), tree.edition());
    let (ast, rows) = (Ast::partial(&tree), edits::item_rows(tree.root()));
    // A check of a formatted source needs the tree no more.
    drop(tree);
    let (mut out, over, facts) = pass(ast).ok_or(Stop::Source)?;
    let over = over
        .into_iter()
        .map(|at| (at as usize, Stop::Over(row(source, at as usize))));
    if out == source {
        return Ok((out, over.map(|(_, stop)| stop).collect()));
    }
    // An unchanged item keeps its layout, so the checks need only the changed ones. The others follow after a defect.
    let ([old, new], _) = edits::parts(source, &out, rows);
    let (old, new) = (parse(&old, edition), parse(&new, edition));
    let is_layout = |(next, _, same): (Vec<u8>, _, F)| next == new.source() && same == facts;
    if !new.diagnostics().iter().any(|d| d.rejects_parse())
        && pass(Ast::partial(&new)).is_some_and(is_layout)
        && guard::difference(&old, &new).is_none()
    {
        return Ok((out, over.map(|(_, stop)| stop).collect()));
    }
    let tree = &parse(source, edition);
    let all = items(tree);
    let mut kept = Kept {
        tree,
        items: over
            .filter_map(|(at, stop)| Some((innermost(&all, at)?, stop)))
            .collect(),
        spans: all,
    };
    let mut more = MORE_PASSES;
    for _ in 0..MOST_PASSES {
        let again = parse(&out, edition);
        let is_rust = !again.diagnostics().iter().any(|d| d.rejects_parse());
        let next = if is_rust {
            Some(kept.put(pass(Ast::partial(&again)).ok_or(Stop::Source)?.0))
        } else {
            None
        };
        more -= 1;
        if let Some(next) = next.filter(|next| *next != out) {
            if more > 0 {
                out = next;
                continue;
            }
            kept.unstable(&out, &next)?;
            out = next;
        } else if let Some(at) = guard::difference(tree, &again) {
            let item = innermost(&kept.spans, at.start);
            kept.add(item, Stop::Changed(row(source, at.start)))?;
        } else if is_rust {
            return Ok((out, kept.items.into_iter().map(|(_, stop)| stop).collect()));
        } else {
            return Err(Stop::Source);
        }
        out = kept.put(out);
        more = MORE_PASSES;
    }
    Err(kept.items.into_iter().next().map_or(Stop::Source, |(_, stop)| stop))
}

/// The items of a source that keep their text.
struct Kept<'a, 's> {
    tree: &'a SyntaxTree<'s>,
    /// The items of the original source. Only the layout changes between passes.
    spans: Vec<Range<usize>>,
    /// The number of each such item in the list of [`items`], in their order, and the reason.
    items: Vec<(usize, Stop)>,
}

impl Kept<'_, '_> {
    /// Put the source of each kept item in the place of its layout.
    fn put(&self, layout: Vec<u8>) -> Vec<u8> {
        if self.items.is_empty() {
            return layout;
        }
        let new = items(&parse(&layout, self.tree.edition()));
        let mut out = Vec::with_capacity(layout.len().max(self.tree.source().len()));
        let mut last = 0;
        for (item, _) in &self.items {
            // The comparison with the source finds an item that the layout lost.
            let Some((at, front)) = new.get(*item).and_then(|at| Some((at, layout.get(last..at.start)?))) else {
                break;
            };
            out.extend_from_slice(front);
            out.extend_from_slice(&self.tree.source()[self.spans[*item].clone()]);
            last = at.end;
        }
        out.extend_from_slice(&layout[last..]);
        out
    }

    /// Let an item keep its source, or the next one around it when it does so already.
    fn add(&mut self, item: Option<usize>, stop: Stop) -> Result<(), Stop> {
        let all = &self.spans;
        let holds = |a: usize, b: usize| all[a].start <= all[b].start && all[b].end <= all[a].end;
        let is_new = |i: &usize| !self.items.iter().any(|(kept, _)| holds(*kept, *i));
        let around = |inner: usize| (0..=inner).rev().filter(move |i| holds(*i, inner));
        let Some(item) = item.filter(|i| *i < all.len()).and_then(|i| around(i).find(is_new)) else {
            return Err(stop);
        };
        self.items.retain(|(kept, _)| !holds(item, *kept));
        self.items.push((item, stop));
        self.items.sort_unstable_by_key(|(kept, _)| *kept);
        Ok(())
    }

    /// Keep the source of the first item whose layout `old` is not its own layout in `new`.
    fn unstable(&mut self, old: &[u8], new: &[u8]) -> Result<(), Stop> {
        let (source, edition) = (self.tree.source(), self.tree.edition());
        let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let to = items(&parse(new, edition));
        let item = innermost(&to, same);
        let from = item.and_then(|i| self.spans.get(i).cloned()).unwrap_or(0..source.len());
        let start = item.map_or(0, |i| to[i].start);
        // A layout moves no word outside the imports, so the number of words in the item names the place in the source.
        let words =
            |text| lex(text, edition).filter(|t| matches!(t.kind, Kind::Ident | Kind::Keyword | Kind::Literal(_)));
        let count = words(&new[start..same]).count();
        let word = words(&source[from.clone()]).take(count + 1).last();
        let place = from.start + word.map_or(0, |t| t.range.start);
        self.add(item, Stop::Unstable(row(source, place)))
    }
}

fn row(source: &[u8], at: usize) -> usize {
    source[..at].iter().filter(|b| **b == b'\n').count()
}

/// The innermost item at a place.
fn innermost(items: &[Range<usize>], at: usize) -> Option<usize> {
    items.iter().rposition(|item| item.contains(&at))
}

/// The items of a tree, each in front of the items inside it. Adjacent imports are one item, and so are adjacent
/// external crates, because a layout can sort and join them.
fn items(tree: &SyntaxTree<'_>) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    let mut last_word = None;
    for node in tree.root().descendants().filter(|n| n.kind() == NodeKind::Item) {
        let (at, word) = (node.range(), movable(node, tree.source()));
        let is_next = |last: &Range<usize>| {
            let gap = tree.source().get(last.end..at.start);
            gap.is_some_and(|gap| lex(gap, tree.edition()).all(|t| is_gap(t.kind)))
        };
        match found.last_mut() {
            Some(last) if word.is_some() && word == last_word && is_next(last) => last.end = at.end,
            _ => found.push(at),
        }
        last_word = word;
    }
    found
}

/// Can this token stand between two items that a layout sorts?
fn is_gap(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None) | Kind::Punct(b';')
    )
}

/// The keyword of an item that a layout can move: an import or an external crate.
fn movable<'a>(item: SyntaxNode<'_>, source: &'a [u8]) -> Option<&'a [u8]> {
    let mut words = item.children().filter_map(|e| match e {
        Element::Token(Kind::Keyword, at) => Some(&source[at]),
        _ => None,
    });
    match (words.next()?, words.next()) {
        (b"extern", Some(b"crate")) => Some(b"crate"),
        (b"use", _) => Some(b"use"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Stop, stable};
    use alloc::borrow::ToOwned;
    use alloc::collections::BTreeSet;
    use alloc::string::String;
    use alloc::vec::Vec;
    use rsc_syntax::{Edition, parse};

    /// The result for a pass that replaces texts. The first replacement is a correct layout, and the others are defects.
    fn run(source: &str, defects: &[(&str, &str)]) -> Result<(String, Vec<Stop>), Stop> {
        let tree = parse(source.as_bytes(), Edition::E2021);
        let (text, kept) = stable(tree, |ast| {
            let mut text = String::from_utf8(ast.src.to_owned()).expect("UTF-8");
            for (from, to) in [("fn  ", "fn ")].iter().chain(defects) {
                text = text.replace(from, to);
            }
            Some((text.into_bytes(), BTreeSet::new(), ()))
        })?;
        Ok((String::from_utf8(text).expect("UTF-8"), kept))
    }

    /// Only the innermost item with a wrong layout keeps its source, and its reason names the row. A formatter that
    /// refuses the file for one wrong item cannot format the file until somebody corrects the formatter.
    #[test]
    fn a_wrong_layout_keeps_the_source_of_the_innermost_item() {
        let source = "fn  a() {}
mod m {
    fn  b() {
        x();
        fn  c() {
            y();
        }
    }
    impl A {
        fn  d() {}
    }
}
";
        let formatted = source.replace("fn  ", "fn ");
        assert_eq!(run(source, &[]), Ok((formatted.clone(), Vec::new())));
        // The lost call, a syntax error, and a row that grows in each pass.
        for (from, to, stop) in [
            ("y();", "", Stop::Changed(5)),
            ("y();", "y y;", Stop::Changed(5)),
            ("y(", "y( ", Stop::Unstable(5)),
        ] {
            let expected = formatted.replace("fn c", "fn  c");
            assert_eq!(run(source, &[(from, to)]), Ok((expected, Vec::from([stop]))), "{to}");
        }
        // The outer item holds the inner one, so its reason is the only one.
        let expected = formatted.replace("fn b", "fn  b").replace("fn c", "fn  c");
        let found = run(source, &[("y();", ""), ("x();", "")]);
        assert_eq!(found, Ok((expected, Vec::from([Stop::Changed(3)]))));
    }

    /// A layout sorts and joins adjacent imports, so they keep their source together. A layout can lose one of them.
    #[test]
    fn adjacent_imports_keep_their_source_together() {
        let source = "use a;

// About b.
pub use b;
fn  f() {}
use c;
";
        let lost = "\n\n// About b.\npub use b;";
        let found = run(source, &[("use a;", "use  a;"), (lost, ""), ("use c;", "use  c;")]);
        let expected = source.replace("fn  ", "fn ").replace("use c", "use  c");
        assert_eq!(found, Ok((expected, Vec::from([Stop::Changed(0)]))));
    }

    /// The file has no layout when no item holds the place, or when too many items keep their source. Each row counts in
    /// the source, so a user finds the place.
    #[test]
    fn a_file_without_a_layout_names_the_row() {
        let source = "fn  a() {}\n// lost\nfn  b() {}\n";
        assert_eq!(run(source, &[("// lost", "")]), Err(Stop::Changed(1)));
        let wrong = |count| run(&"fn  a() { x(); }\n".repeat(count), &[("x();", "")]);
        let kept = (0..60).map(Stop::Changed).collect();
        assert_eq!(wrong(60), Ok(("fn  a() { x(); }\n".repeat(60), kept)));
        assert_eq!(wrong(70), Err(Stop::Changed(0)));
    }
}
