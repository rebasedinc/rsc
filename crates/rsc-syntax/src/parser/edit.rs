//! Restart the grammar at an unchanged boundary. Keep all coordinates in the original byte system.

use alloc::{collections::BTreeSet, vec::Vec};
use core::ops::Range;

use super::{E, Grammar, N, Parser, Records, Scope, file, preorder};
use crate::{
    Edition, Kind, Lexer, ParseDiagnostic, SyntaxTree,
    tree::{Leaf, Record, Shared, Table, Tables},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Entry {
    Declaration(bool),
    Statement,
    Block(bool),
    Tokens,
}

// The same token can start a statement and its first block. Record both in entry order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Point {
    first: u32,
    entry: Entry,
    scope: Scope,
    depth: u8,
    in_condition: bool,
    in_generic_bound: bool,
    chain_allowed: bool,
}

impl Parser<'_> {
    pub(super) fn record(&mut self, entry: Entry) {
        if let Some(points) = &mut self.points {
            assert!(points.slice().last().is_none_or(|point| point.first <= self.pos));
            let point = Point {
                first: self.pos,
                entry,
                scope: self.scope,
                depth: u8::try_from(self.depth).expect("bounded grammar depth"),
                in_condition: self.in_condition,
                in_generic_bound: self.in_generic_bound,
                chain_allowed: self.chain_allowed,
            };
            points.push_with(point, Vec::push);
        }
    }
}

/// An immutable source revision for readers that outlive the caller's buffer.
/// Clones keep the same source, syntax and grammar entries alive.
#[derive(Clone, Debug)]
pub struct OwnedRevision {
    data: Shared<Document>,
    reparsed: Option<(N, Range<usize>)>,
}

#[derive(Debug)]
struct Document {
    source: Vec<u8>,
    tables: Tables,
    points: Table<Point>,
}

impl OwnedRevision {
    /// Take ownership of the source allocation and parse it in this edition.
    pub fn new(source: Vec<u8>, edition: Edition) -> Self {
        Self::build(source, |bytes| ParseRevision::new(bytes, edition))
    }

    /// Take ownership of a complete expression file, such as an `include!` initializer.
    pub fn expression(source: Vec<u8>, edition: Edition) -> Self {
        Self::build(source, |bytes| ParseRevision::expression(bytes, edition))
    }

    /// Keep the previous revision intact. Equal bytes keep its original allocation.
    pub fn update(&self, source: Vec<u8>) -> Self {
        if source == self.data.source {
            return Self {
                data: self.data.clone(),
                reparsed: None,
            };
        }
        let old = self.borrowed();
        Self::build(source, |bytes| old.changed(bytes))
    }

    /// Borrow the file and its grammar entries for a temporary edit. An included expression has a different grammar.
    pub fn as_file(&self) -> Option<ParseRevision<'_>> {
        (self.data.tables.grammar == Grammar::Items).then(|| self.borrowed())
    }

    fn borrowed(&self) -> ParseRevision<'_> {
        ParseRevision {
            tree: self.tree(),
            points: self.data.points.clone(),
            reparsed: self.reparsed.clone(),
        }
    }

    fn build(source: Vec<u8>, parse: impl FnOnce(&[u8]) -> ParseRevision<'_>) -> Self {
        let ParseRevision { tree, points, reparsed } = parse(&source);
        let tables = tree.tables;
        Self {
            data: Shared::new(Document { source, tables, points }),
            reparsed,
        }
    }

    /// Sum the capacities in bytes of distinct source, token, node, diagnostic and restart buffers.
    /// This excludes handles, vector headers, reference counts and allocator overhead.
    pub fn buffer_bytes<'a>(revisions: impl IntoIterator<Item = &'a Self>) -> usize {
        fn buffer<T>(data: &Vec<T>) -> (*const u8, usize) {
            (data.as_ptr().cast(), data.capacity() * size_of::<T>())
        }
        let mut seen = BTreeSet::new();
        let mut total = 0;
        for revision in revisions {
            let data = &revision.data;
            for (address, bytes) in [
                buffer(&data.source),
                buffer(&data.tables.leaves),
                buffer(&data.tables.nodes),
                buffer(&data.tables.errors),
                buffer(&data.points),
            ] {
                if bytes != 0 && seen.insert(address) {
                    total += bytes;
                }
            }
        }
        total
    }

    /// Bind this view while reading nodes. Views of the same revision share their syntax.
    pub fn tree(&self) -> SyntaxTree<'_> {
        SyntaxTree::new(&self.data.source, self.data.tables.clone())
    }

    /// Return the changed node and its new byte range, or `None` for equal bytes.
    pub fn reparsed(&self) -> Option<(N, Range<usize>)> {
        self.reparsed.clone()
    }
}

/// A parsed source and the grammar entries that permit later local edits.
/// The caller keeps the bytes alive. Ordinary [`crate::parse`] calls retain no entries.
#[derive(Debug)]
pub struct ParseRevision<'s> {
    tree: SyntaxTree<'s>,
    pub(super) points: Table<Point>,
    reparsed: Option<(N, Range<usize>)>,
}

impl<'s> ParseRevision<'s> {
    /// Parse a complete revision under the specified Rust edition.
    pub fn new(source: &'s [u8], edition: Edition) -> Self {
        Self::parse(source, edition, Grammar::Items, None)
    }

    /// Parse a complete expression file. Edits retain the grammar of [`crate::parse_expression`].
    pub fn expression(source: &'s [u8], edition: Edition) -> Self {
        Self::parse(source, edition, Grammar::Expression, None)
    }

    fn parse(source: &'s [u8], edition: Edition, grammar: Grammar, previous: Option<&ParseRevision<'_>>) -> Self {
        let mut points = Table::Inline(Vec::new());
        let tree = file(source, edition, grammar, Some(&mut points), previous);
        Self {
            tree,
            points,
            reparsed: Some((N::File, 0..source.len())),
        }
    }

    /// Borrow the same lossless tree that a complete parse would produce.
    pub fn tree(&self) -> &SyntaxTree<'s> {
        &self.tree
    }

    /// Borrow the source and share the immutable syntax tables with another reader of this revision.
    pub fn snapshot(&self) -> SyntaxTree<'s> {
        self.tree.clone()
    }

    /// The replacement grammar node and its byte range in the new source. Equal bytes require no parse.
    pub fn reparsed(&self) -> Option<(N, Range<usize>)> {
        self.reparsed.clone()
    }

    /// Parse the changed bytes in this edition. The old tree remains available to its readers.
    /// A change without a safe grammar boundary requires a complete parse.
    pub fn update<'t>(&self, source: &'t [u8]) -> ParseRevision<'t> {
        let old = &self.tree;
        if core::ptr::eq(old.source, source) || old.source == source {
            return ParseRevision {
                tree: SyntaxTree::new(source, old.tables.clone()),
                points: self.points.clone(),
                reparsed: None,
            };
        }
        self.changed(source)
    }

    fn changed<'t>(&self, source: &'t [u8]) -> ParseRevision<'t> {
        let old = &self.tree;
        if source.len() < u32::MAX as usize
            && old.source.len() < u32::MAX as usize
            && let Some(next) = self.local(source, changed_bytes(old.source, source))
        {
            return next;
        }
        // Recovery can require a complete parse even when only the spelling of a token changed.
        let mut next = ParseRevision::parse(source, old.edition(), old.tables.grammar, Some(self));
        let tables = &mut next.tree.tables;
        tables.nodes.reuse(&old.tables.nodes);
        tables.errors.reuse(&old.tables.errors);
        next
    }

    fn local<'t>(&self, source: &'t [u8], edit: Range<usize>) -> Option<ParseRevision<'t>> {
        let old = &self.tree;
        // Preorder edges skip the complete subtrees to the left of the edit.
        let mut candidates = Vec::new();
        let mut index = 1;
        while let Some(&node) = old.tables.nodes.get(index) {
            let start = old.offset(node.first);
            if start > edit.start {
                break;
            }
            let end = old.offset(node.end);
            if end < edit.end {
                index = node.edge as usize;
                continue;
            }
            // Match-arm syntax can depend on an exclamation mark anywhere in the pattern.
            if node.kind == N::Pattern {
                break;
            }
            if node.kind == N::Literal && node.end == node.first + 1
                || start < edit.start
                    && edit.end < end
                    && matches!(node.kind, N::Item | N::Statement | N::Block | N::TokenTree)
            {
                candidates.push((index, start..source.len() - (old.source.len() - end)));
            }
            index += 1;
        }
        // Each candidate is an enclosing grammar entry. The parser bounds nesting at these entries.
        for (id, range) in candidates.into_iter().rev() {
            let node = old.tables.nodes[id];
            // Recovery before this entry can affect its grammar. A later diagnostic moves with its token.
            // An outer rule can diagnose the first token of a child, so also protect both boundary tokens.
            let end = old.offset(node.end);
            if old
                .tables
                .errors
                .iter()
                .take_while(|d| d.range.start <= end)
                .any(|d| d.range.start >= range.start || !matches!(d.reason, E::RequiresFeature(_)))
            {
                return None;
            }
            if node.kind == N::Literal {
                if let Some(next) = self.literal(source, node, range) {
                    return Some(next);
                }
                continue;
            }
            let first = self.points.partition_point(|point| point.first < node.first);
            let Some(point) = self.points[first..]
                .iter()
                .take_while(|p| p.first == node.first)
                .position(|point| point.entry.accepts(node.kind))
            else {
                continue;
            };
            if let Some(next) = self.replace(source, id, range, first + point) {
                return Some(next);
            }
        }
        None
    }

    fn retained_errors(&self, old_end: usize, new_end: usize) -> Table<ParseDiagnostic> {
        let prior = &self.tree.tables.errors;
        if old_end == new_end || prior.last().is_none_or(|d| d.range.start < old_end) {
            return prior.clone();
        }
        let errors = prior.iter().cloned().map(|mut error| {
            if error.range.start >= old_end {
                let moved = |at: usize| new_end + (at - old_end);
                error.range = moved(error.range.start)..moved(error.range.end);
            }
            error
        });
        Table::new(errors.collect(), true)
    }

    // A literal expression owns just one complete token. Separators prevent a new prefix or suffix
    // from changing the preceding token. Scan with the real following bytes to check the other end.
    fn literal<'t>(&self, source: &'t [u8], node: Record, range: Range<usize>) -> Option<ParseRevision<'t>> {
        let old = &self.tree;
        let index = node.first as usize;
        if index != 0
            && !matches!(
                old.tables.leaves[index - 1].kind,
                Kind::Whitespace | Kind::Punct(b'(' | b'[' | b'{' | b'=' | b',' | b';')
            )
        {
            return None;
        }
        let token = self.lexer(source, range.start).next()?;
        if token.range != range
            || token.error.is_some()
            || !matches!(token.kind, Kind::Literal(_))
            || token.kind != old.tables.leaves[index].kind
        {
            return None;
        }
        let mut tables = old.tables.clone();
        // The last token ends at the source length. No stored offset follows it.
        if source.len() != old.source.len() && index + 1 < tables.leaves.len() {
            let end = old.offset(node.end);
            let next = index + 1;
            tables.leaves = tables.leaves.splice(next..next, &[], end, range.end);
            tables.errors = self.retained_errors(end, range.end);
        }
        Some(ParseRevision {
            tree: SyntaxTree::new(source, tables),
            points: self.points.clone(),
            reparsed: Some((N::Literal, range)),
        })
    }

    fn lexer<'t>(&self, source: &'t [u8], offset: usize) -> Lexer<'t> {
        Lexer {
            source,
            edition: self.tree.edition(),
            offset,
            preamble: offset == 0,
        }
    }

    fn replace<'t>(
        &self,
        source: &'t [u8],
        id: usize,
        range: Range<usize>,
        checkpoint: usize,
    ) -> Option<ParseRevision<'t>> {
        let old = &self.tree;
        let node = old.tables.nodes[id];
        let point = self.points[checkpoint];
        let last = old.tables.leaves[(node.end - 1) as usize].kind;
        if !matches!(last, Kind::Punct(b';' | b'}' | b')' | b']')) {
            return None;
        }
        let mut p = Parser::new(&source[..range.end], old.edition());
        let mut lexer = self.lexer(source, range.start);
        let mut leaves = Vec::new();
        while lexer.offset < range.end {
            let token = lexer.next()?;
            if token.range.end > range.end || token.error.is_some() {
                return None;
            }
            super::push_syntax(&mut leaves, p.leaf(token));
        }
        p.tree.leaves = &leaves;
        if p.current()? != old.tables.leaves[node.first as usize].kind
            || p.word() != &old.source[range.start..old.offset(node.first + 1)]
            || p.tree.leaves.last()?.kind != last
            || p.inner_attr()
        {
            return None;
        }
        p.scope = point.scope;
        p.depth = usize::from(point.depth);
        p.in_condition = point.in_condition;
        p.in_generic_bound = point.in_generic_bound;
        p.chain_allowed = point.chain_allowed;
        p.points = Some(Records::New(Vec::new()));
        match point.entry {
            Entry::Declaration(body) => {
                // Only the enclosing item list can confirm a placement error.
                if p.declaration(body).is_some() {
                    return None;
                }
            }
            Entry::Statement => p.statement(true),
            Entry::Block(inner) => p.block_inner(inner),
            Entry::Tokens => {
                if !p.token_tree() {
                    return None;
                }
            }
        }
        let root = *p.tree.nodes.last()?;
        if p.overflow
            || !p.tree.errors.is_empty()
            || root.edge != 0
            || root.kind != node.kind
            || root.first != 0
            || root.end != p.len()
        {
            return None;
        }
        preorder(&mut p.tree.nodes);
        self.splice(source, id, range, checkpoint, p)
    }

    fn splice<'t>(
        &self,
        source: &'t [u8],
        id: usize,
        range: Range<usize>,
        checkpoint: usize,
        mut fragment: Parser<'_>,
    ) -> Option<ParseRevision<'t>> {
        let old = &self.tree;
        let node = old.tables.nodes[id];
        let end = node.end as usize;
        let edge = node.edge as usize;
        let new_end = node.first as usize + fragment.tree.leaves.len();
        let new_edge = id + fragment.tree.nodes.len();
        let node_count = new_edge.checked_add(old.tables.nodes.len() - edge)?;
        if node_count >= u32::MAX as usize {
            return None;
        }
        let old_end = old.offset(node.end);
        let leaves = old
            .tables
            .leaves
            .splice(node.first as usize..end, fragment.tree.leaves, old_end, range.end);
        let base = u32::try_from(id).expect("node index fits");
        for record in &mut fragment.tree.nodes {
            record.first += node.first;
            record.end += node.first;
            record.edge += base;
        }
        let nodes = old.tables.nodes.replace(
            id..edge,
            &fragment.tree.nodes,
            new_end != end || new_edge != edge,
            |data, after| {
                // Only ancestors cross the edit. Skip each earlier sibling and all its descendants.
                let mut i = 0;
                while i < id {
                    let record = &mut data[i];
                    if record.edge > base {
                        record.end = shifted(record.end, new_end, end);
                        record.edge = shifted(record.edge, new_edge, edge);
                        i += 1;
                    } else {
                        i = record.edge as usize;
                    }
                }
                data.extend(after.iter().map(|record| Record {
                    first: shifted(record.first, new_end, end),
                    end: shifted(record.end, new_end, end),
                    edge: shifted(record.edge, new_edge, edge),
                    kind: record.kind,
                }));
            },
        );
        let next = self.points.partition_point(|p| p.first < node.end);
        let mut replaced = fragment.points?.into_vec();
        for point in &mut replaced {
            point.first += node.first;
        }
        let points = self.points.replace(
            checkpoint..next,
            &replaced,
            new_end != end && next < self.points.len(),
            |data, after| {
                data.extend(after.iter().map(|point| Point {
                    first: shifted(point.first, new_end, end),
                    ..*point
                }));
            },
        );
        Some(ParseRevision {
            tree: SyntaxTree::new(
                source,
                Tables {
                    edition: old.edition(),
                    grammar: old.tables.grammar,
                    leaves,
                    nodes,
                    errors: self.retained_errors(old_end, range.end),
                },
            ),
            points,
            reparsed: Some((node.kind, range)),
        })
    }
}

impl Table<Leaf> {
    fn splice(&self, range: Range<usize>, fragment: &[Leaf], old: usize, new: usize) -> Self {
        self.replace(range, fragment, new != old, |data, after| {
            data.extend(after.iter().map(|leaf| Leaf {
                start: shifted(leaf.start, new, old),
                kind: leaf.kind,
            }));
        })
    }
}

impl<T: Clone + PartialEq> Table<T> {
    fn reuse(&mut self, prior: &Self) {
        if self == prior {
            *self = prior.clone();
        }
    }

    // The fragment uses file coordinates. Only a change of coordinates can affect records outside it.
    fn replace(&self, range: Range<usize>, fragment: &[T], moved: bool, shift: impl FnOnce(&mut Vec<T>, &[T])) -> Self {
        if !moved && self[range.clone()] == *fragment {
            return self.clone();
        }
        let mut data = Vec::with_capacity(self.len() - range.len() + fragment.len());
        data.extend_from_slice(&self[..range.start]);
        data.extend_from_slice(fragment);
        let after = &self[range.end..];
        if moved {
            shift(&mut data, after);
        } else {
            data.extend_from_slice(after);
        }
        Self::new(data, true)
    }
}

impl Entry {
    fn accepts(self, kind: N) -> bool {
        matches!(
            (self, kind),
            (Self::Declaration(_), N::Item)
                | (Self::Statement, N::Statement | N::Item)
                | (Self::Block(_), N::Block)
                | (Self::Tokens, N::TokenTree)
        )
    }
}

/// Skip equal blocks before comparing individual bytes. The suffix cannot overlap the prefix.
fn changed_bytes(old: &[u8], new: &[u8]) -> Range<usize> {
    fn equal<T: Eq>(a: impl IntoIterator<Item = T>, b: impl IntoIterator<Item = T>) -> usize {
        a.into_iter().zip(b).take_while(|(x, y)| x == y).count()
    }

    const BLOCK: usize = 64;
    let start = BLOCK * equal(old.as_chunks::<BLOCK>().0, new.as_chunks::<BLOCK>().0);
    let prefix = start + equal(&old[start..], &new[start..]);
    let (a, b) = (&old[prefix..], &new[prefix..]);
    let suffix = BLOCK
        * equal(
            a.as_rchunks::<BLOCK>().1.iter().rev(),
            b.as_rchunks::<BLOCK>().1.iter().rev(),
        );
    let tail = equal(a[..a.len() - suffix].iter().rev(), b[..b.len() - suffix].iter().rev());
    prefix..old.len() - suffix - tail
}

fn shifted(index: u32, new: usize, old: usize) -> u32 {
    u32::try_from(new + (index as usize - old)).expect("shifted index fits its new array")
}
