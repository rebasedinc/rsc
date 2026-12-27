//! The expressions in the arguments of a call. The rules of its macro tell which tokens make one.

use super::origins::{Piece, Stream};
use super::{Expanded, Invisible};
use crate::Crate;
use rsc_syntax::NodeKind as N;
use std::collections::BTreeMap;
use std::ops::Range;

impl Expanded<'_> {
    /// The facts of the crate as the source writes it. The group of a call has a node for each expression that `facts`,
    /// the facts after the expansion, reads from its tokens.
    pub fn written(&self, facts: &Crate<'_>) -> Crate<'_> {
        // The selected branch of a `cfg_if!` is one more tree of its file.
        let mut known: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
        for (file, (path, _)) in facts.files().enumerate() {
            self.arguments(facts, file, known.entry(path).or_default());
        }
        let list = |all: BTreeMap<_, _>| all.into_iter().map(|(start, end)| start..end).collect::<Vec<_>>();
        let known: BTreeMap<_, _> = known.into_iter().map(|(path, all)| (path, list(all))).collect();
        Crate::from_loaded(self.loaded(true), &self.input, None, |path| {
            known.get(path).map_or(&[], Vec::as_slice)
        })
    }

    /// Find the ranges of a source file in the arguments of calls that the expansion reads as one active expression. Of
    /// the ranges with the same start, `found` has the end of the longest one.
    fn arguments(&self, facts: &Crate<'_>, file: usize, found: &mut BTreeMap<usize, usize>) -> Option<()> {
        let (path, tree) = facts.files().nth(file)?;
        let id = self.file(path)?;
        let Stream { buffer, pieces } = self.streams.get(&id)?;
        let place = |i: usize| self.argument(pieces.get(i)?).filter(|_| pieces[i].file as usize == id);
        // The next token with a place in an argument, the end of the last subtree without one, and the token that
        // refused the last node.
        let (mut next, mut hidden, mut other) = (0, 0, 0);
        for node in tree.root().descendants() {
            let (range, positions) = (node.range(), node.positions());
            if positions.start < hidden {
                continue;
            }
            while next < pieces.len() && (buffer.start(next) < Some(range.start) || place(next).is_none()) {
                next += 1;
            }
            let other_grammar = matches!(
                node.kind(),
                N::Attribute | N::Generics | N::Pattern | N::Type | N::Visibility | N::Where
            );
            if other_grammar || buffer.start(next).is_none_or(|at| at >= range.end) {
                hidden = positions.end;
                continue;
            }
            if !matches!(
                node.kind(),
                N::Aggregate | N::Binary | N::Block | N::Expression | N::Literal | N::Postfix | N::Prefix | N::Range
            ) {
                continue;
            }
            let all = buffer.closed(buffer.indices(range.clone()));
            let mut tokens = all
                .clone()
                .filter(|&i| !matches!(pieces[i].invisible, Some((Invisible::MetaVar(_), _))));
            let (first, last) = (tokens.clone().next(), tokens.clone().next_back());
            let (Some(first), Some(last)) = (first.and_then(place), last.and_then(place)) else {
                continue;
            };
            let inside = |i: usize| {
                let span = pieces[i].span();
                let at = self.outer(&span);
                at.is_some_and(|at| at.file == id && first.start <= at.range.start && at.range.end <= last.end)
            };
            let known = found.get(&first.start).is_some_and(|&end| end >= last.end);
            if known || all.contains(&other) && !inside(other) {
                continue;
            }
            match tokens.find(|&i| !inside(i)) {
                Some(i) => other = i,
                None if facts.active(file, &range) == Some(false) => {}
                None => _ = found.insert(first.start, last.end),
            }
        }
        Some(())
    }

    /// The range of a token in the arguments of a written call. The first and the last token of an output stand for a
    /// call that is itself in such arguments.
    fn argument(&self, piece: &Piece) -> Option<Range<usize>> {
        let step = piece.step.as_ref().filter(|_| piece.context == 0)?;
        if piece.invisible.is_none() {
            return Some(piece.start as usize..piece.end as usize);
        }
        let call = self.calls.get(step.call)?;
        call.parent.map(|_| call.site.range.clone())
    }
}
