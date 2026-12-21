//! The alignment of the significant tokens of two revisions of one source. It maps a place of the new revision to the
//! old one, and gives each region where the revisions differ. Whitespace and ordinary comments are not significant: a
//! change of them moves places and changes no region. A documentation comment is significant.

use alloc::vec::Vec;
use core::ops::Range;

use crate::{Doc, Kind, SyntaxTree};

/// The significant tokens of two revisions of one source, and the regions where they differ.
#[derive(Clone, Debug)]
pub struct Alignment {
    old: Vec<Range<usize>>,
    new: Vec<Range<usize>>,
    /// For each token of `old`, the index of the equal token of `new`. `None` for a changed token.
    old_to_new: Vec<Option<usize>>,
    /// For each token of `new`, the index of the equal token of `old`. `None` for a changed token.
    new_to_old: Vec<Option<usize>>,
    changes: Vec<Change>,
}

/// A region of changed significant tokens, as bytes of each revision. A side with no token is the empty range at the
/// end of the significant token before the region, or at 0.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Change {
    /// The bytes of the region in the old revision.
    pub old: Range<usize>,
    /// The bytes of the region in the new revision.
    pub new: Range<usize>,
}

/// The significant tokens of `tree` in source order.
fn significant(tree: &SyntaxTree<'_>) -> Vec<(Kind, Range<usize>)> {
    (tree.root().tokens())
        .filter(|(kind, _)| {
            !matches!(
                kind,
                Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
            )
        })
        .collect()
}

/// The kind and the bytes of a token of `source`. Two tokens are equal when both are equal.
fn spelling<'s>(source: &'s [u8], (kind, range): &(Kind, Range<usize>)) -> (Kind, Option<&'s [u8]>) {
    (*kind, source.get(range.clone()))
}

impl Alignment {
    /// Aligns the significant tokens of `old` with those of `new`, with the fewest removed and added tokens. `None` when
    /// the regions between the equal start and the equal end differ by more than `limit` removed and added tokens, and
    /// neither of them is empty. The work is at most the token count times `limit`, and the memory the square of
    /// `limit` in 4-byte entries.
    pub fn new(old: &SyntaxTree<'_>, new: &SyntaxTree<'_>, limit: usize) -> Option<Self> {
        let (a, b) = (significant(old), significant(new));
        let (a_source, b_source) = (old.source(), new.source());
        let same = |i: usize, j: usize| spelling(a_source, &a[i]) == spelling(b_source, &b[j]);
        let head = (0..a.len().min(b.len())).take_while(|&i| same(i, i)).count();
        let tail = (1..=(a.len() - head).min(b.len() - head))
            .take_while(|&back| same(a.len() - back, b.len() - back))
            .count();
        let mut pairs: Vec<(usize, usize)> = (0..head).map(|i| (i, i)).collect();
        let (a_end, b_end) = (a.len() - tail, b.len() - tail);
        if head < a_end && head < b_end {
            let middle = shortest(a_end - head, b_end - head, limit, |i, j| same(head + i, head + j))?;
            pairs.extend(middle.into_iter().map(|(i, j)| (head + i, head + j)));
        }
        pairs.extend((0..tail).map(|back| (a_end + back, b_end + back)));
        let (mut old_to_new, mut new_to_old) = (alloc::vec![None; a.len()], alloc::vec![None; b.len()]);
        for &(i, j) in &pairs {
            old_to_new[i] = Some(j);
            new_to_old[j] = Some(i);
        }
        let old: Vec<_> = a.into_iter().map(|(_, range)| range).collect();
        let new: Vec<_> = b.into_iter().map(|(_, range)| range).collect();
        // Each region lies between two equal pairs, or between one of them and an end of the sources.
        let mut changes = Vec::new();
        let mut previous: Option<(usize, usize)> = None;
        for pair in pairs.into_iter().map(Some).chain([None]) {
            let (from_old, from_new) = previous.map_or((0, 0), |(i, j)| (i + 1, j + 1));
            let (to_old, to_new) = pair.unwrap_or((old.len(), new.len()));
            if from_old < to_old || from_new < to_new {
                let side = |tokens: &[Range<usize>], from: usize, to: usize| match tokens.get(from..to) {
                    Some([first, .., last]) => first.start..last.end,
                    Some([only]) => only.clone(),
                    _ => {
                        let at = from
                            .checked_sub(1)
                            .and_then(|before| tokens.get(before))
                            .map_or(0, |token| token.end);
                        at..at
                    }
                };
                changes.push(Change {
                    old: side(&old, from_old, to_old),
                    new: side(&new, from_new, to_new),
                });
            }
            previous = pair;
        }
        Some(Self {
            old,
            new,
            old_to_new,
            new_to_old,
            changes,
        })
    }

    /// Each region where the revisions differ, in source order.
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// The byte of the old revision at the place of byte `at` of the new revision. Each significant token that holds
    /// `at`, as one of its bytes or as the byte after its end, must be unchanged. `None` for a byte of a changed token,
    /// next to one, or outside each significant token.
    pub fn old_byte(&self, at: usize) -> Option<usize> {
        let first = self.new.partition_point(|token| token.end < at);
        let mut found = None;
        for (index, token) in (first..)
            .zip(&self.new[first..])
            .take_while(|(_, token)| token.start <= at)
        {
            let old = &self.old[self.new_to_old[index]?];
            found.get_or_insert(old.start + (at - token.start));
        }
        found
    }

    /// The bytes in the new revision of `range` of the old revision, which lies in one unchanged significant token.
    pub fn new_range(&self, range: Range<usize>) -> Option<Range<usize>> {
        let index = self.old.partition_point(|token| token.end <= range.start);
        let token = self
            .old
            .get(index)
            .filter(|token| token.start <= range.start && range.end <= token.end)?;
        let new = &self.new[self.old_to_new[index]?];
        Some(new.start + (range.start - token.start)..new.start + (range.end - token.start))
    }
}

/// The equal pairs of a shortest edit from a sequence of `n` items to one of `m` items, where `same(i, j)` compares
/// item `i` of the first with item `j` of the second (Myers, "An O(ND) Difference Algorithm and Its Variations", 1986).
/// `None` when the edit removes and adds more than `limit` items, unless one sequence is empty.
fn shortest(n: usize, m: usize, limit: usize, same: impl Fn(usize, usize) -> bool) -> Option<Vec<(usize, usize)>> {
    if n == 0 || m == 0 {
        return Some(Vec::new());
    }
    let mut steps = Steps {
        n: isize::try_from(n).ok()?,
        m: isize::try_from(m).ok()?,
        steps: Vec::new(),
    };
    for d in 0..=limit.min(n + m) {
        let di = isize::try_from(d).ok()?;
        let mut step = Vec::with_capacity(d + 1);
        let mut end = false;
        for k in (-di..=di).step_by(2) {
            let point = steps.entry(d, k).and_then(|(x, _)| {
                let (mut x, mut y) = (usize::try_from(x).ok()?, usize::try_from(x - k).ok()?);
                while x < n && y < m && same(x, y) {
                    (x, y) = (x + 1, y + 1);
                }
                end |= x == n && y == m;
                u32::try_from(x).ok()
            });
            step.push(point.unwrap_or(NONE));
        }
        steps.steps.push(step);
        if end {
            return Some(steps.pairs());
        }
    }
    None
}

/// A diagonal that no path of a step reaches.
const NONE: u32 = u32::MAX;

/// The furthest reaching paths of the search of [`shortest`] on a grid of `n` by `m` items.
struct Steps {
    n: isize,
    m: isize,
    /// Step `d` holds the furthest `x` on each diagonal `k = x - y` from `-d` to `d` in steps of 2, or [`NONE`].
    steps: Vec<Vec<u32>>,
}

impl Steps {
    /// The furthest `x` of step `d` on diagonal `k`.
    fn x(&self, d: usize, k: isize) -> Option<isize> {
        let index = usize::try_from(k.checked_add(isize::try_from(d).ok()?)?).ok()? / 2;
        let x = *self.steps.get(d)?.get(index)?;
        if x == NONE { None } else { isize::try_from(x).ok() }
    }

    /// The `x` where step `d` enters diagonal `k` before its run of equal items, and whether it added an item of the
    /// second sequence (a move down) rather than removed one of the first. The forward search and the walk back take
    /// the same move, so the walk follows the found path.
    fn entry(&self, d: usize, k: isize) -> Option<(isize, bool)> {
        let Some(before) = d.checked_sub(1) else {
            return (k == 0).then_some((0, false));
        };
        let inside = |x: isize| x <= self.n && (0..=self.m).contains(&(x - k));
        let down = self.x(before, k + 1).filter(|&x| inside(x));
        let right = self.x(before, k - 1).map(|x| x + 1).filter(|&x| inside(x));
        match (down, right) {
            (Some(down), Some(right)) if down >= right => Some((down, true)),
            (Some(down), None) => Some((down, true)),
            (_, Some(right)) => Some((right, false)),
            (None, None) => None,
        }
    }

    /// The equal pairs of the path that reaches `(n, m)` in the last step, in order.
    fn pairs(&self) -> Vec<(usize, usize)> {
        let mut pairs = Vec::new();
        let (mut x, mut y) = (self.n, self.m);
        for d in (0..self.steps.len()).rev() {
            let k = x - y;
            let Some((start, down)) = self.entry(d, k) else {
                break;
            };
            while x > start && y > start - k {
                (x, y) = (x - 1, y - 1);
                pairs.push((x.unsigned_abs(), y.unsigned_abs()));
            }
            if d > 0 {
                if down {
                    y -= 1;
                } else {
                    x -= 1;
                }
            }
        }
        pairs.reverse();
        pairs
    }
}
