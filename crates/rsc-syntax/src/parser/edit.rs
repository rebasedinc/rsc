//! Restart the grammar at an unchanged boundary. Keep all coordinates in the original byte system.

use alloc::vec::Vec;
use core::ops::Range;

use super::{E, N, Parser, Scope, file, preorder};
use crate::{Edition, Kind, Lexer, ParseDiagnostic, SyntaxTree, tree::Record};

#[derive(Clone, Copy, Debug)]
pub(super) enum Entry {
    Declaration(bool),
    Statement,
    Block(bool),
    Tokens,
}

// The same token can start a statement and its first block. Record both in entry order.
#[derive(Clone, Copy, Debug)]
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
            assert!(points.last().is_none_or(|point| point.first <= self.pos));
            points.push(Point {
                first: self.pos,
                entry,
                scope: self.scope,
                depth: u8::try_from(self.depth).expect("bounded grammar depth"),
                in_condition: self.in_condition,
                in_generic_bound: self.in_generic_bound,
                chain_allowed: self.chain_allowed,
            });
        }
    }
}

/// A parsed source and the grammar entries that permit later local edits.
/// The caller keeps the bytes alive. Ordinary [`crate::parse`] calls retain no entries.
#[derive(Debug)]
pub struct ParseRevision<'s> {
    tree: SyntaxTree<'s>,
    points: Vec<Point>,
    reparsed: Option<(N, Range<usize>)>,
}

impl<'s> ParseRevision<'s> {
    /// Parse a complete revision under the specified Rust edition.
    pub fn new(source: &'s [u8], edition: Edition) -> Self {
        let mut points = Vec::new();
        let tree = file(source, edition, super::Input::Editable(&mut points));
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

    /// The replacement grammar node and its byte range in the new source. Equal bytes require no parse.
    pub fn reparsed(&self) -> Option<(N, Range<usize>)> {
        self.reparsed.clone()
    }

    /// Parse the changed bytes in this edition. The old tree remains available to its readers.
    /// A change without a safe grammar boundary requires a complete parse.
    pub fn update<'t>(&self, source: &'t [u8]) -> ParseRevision<'t> {
        let old = &self.tree;
        if old.source == source {
            return ParseRevision {
                tree: SyntaxTree {
                    source,
                    edition: old.edition,
                    leaves: old.leaves.clone(),
                    nodes: old.nodes.clone(),
                    errors: old.errors.clone(),
                },
                points: self.points.clone(),
                reparsed: None,
            };
        }
        if source.len() < u32::MAX as usize && old.source.len() < u32::MAX as usize {
            let prefix = old.source.iter().zip(source).take_while(|(a, b)| a == b).count();
            let suffix = old.source[prefix..]
                .iter()
                .rev()
                .zip(source[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            if let Some(next) = self.local(source, prefix..old.source.len() - suffix) {
                return next;
            }
        }
        ParseRevision::new(source, old.edition)
    }

    fn local<'t>(&self, source: &'t [u8], edit: Range<usize>) -> Option<ParseRevision<'t>> {
        let old = &self.tree;
        // Preorder edges skip the complete subtrees to the left of the edit.
        let mut candidates = Vec::new();
        let mut index = 1;
        while let Some(&node) = old.nodes.get(index) {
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
            let node = old.nodes[id];
            // Recovery before this entry can affect its grammar. A later diagnostic moves with its token.
            // An outer rule can diagnose the first token of a child, so also protect both boundary tokens.
            let end = old.offset(node.end);
            if old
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

    fn retained_errors(&self, old_end: usize, new_end: usize) -> Vec<ParseDiagnostic> {
        let mut errors = self.tree.errors.clone();
        for error in &mut errors {
            if error.range.start >= old_end {
                let moved = |at: usize| new_end + (at - old_end);
                error.range = moved(error.range.start)..moved(error.range.end);
            }
        }
        errors
    }

    // A literal expression owns just one complete token. Separators prevent a new prefix or suffix
    // from changing the preceding token. Scan with the real following bytes to check the other end.
    fn literal<'t>(&self, source: &'t [u8], node: Record, range: Range<usize>) -> Option<ParseRevision<'t>> {
        let old = &self.tree;
        let index = node.first as usize;
        let previous = old.leaves.get(index.checked_sub(1)?)?;
        if !matches!(
            previous.kind,
            Kind::Whitespace | Kind::Punct(b'(' | b'[' | b'{' | b'=' | b',' | b';')
        ) {
            return None;
        }
        let token = self.lexer(source, range.start).next()?;
        if token.range != range
            || token.error.is_some()
            || !matches!(token.kind, Kind::Literal(_))
            || token.kind != old.leaves[index].kind
        {
            return None;
        }
        let mut leaves = old.leaves.clone();
        if source.len() != old.source.len() {
            for leaf in &mut leaves[index + 1..] {
                leaf.start = shifted(leaf.start, range.end, old.offset(node.end));
            }
        }
        Some(ParseRevision {
            tree: SyntaxTree {
                source,
                edition: old.edition,
                leaves,
                nodes: old.nodes.clone(),
                errors: self.retained_errors(old.offset(node.end), range.end),
            },
            points: self.points.clone(),
            reparsed: Some((N::Literal, range)),
        })
    }

    fn lexer<'t>(&self, source: &'t [u8], offset: usize) -> Lexer<'t> {
        Lexer {
            source,
            edition: self.tree.edition,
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
        let node = old.nodes[id];
        let point = self.points[checkpoint];
        let last = old.leaves[(node.end - 1) as usize].kind;
        if !matches!(last, Kind::Punct(b';' | b'}' | b')' | b']')) {
            return None;
        }
        let mut p = Parser::new(&source[..range.end], old.edition);
        let mut lexer = self.lexer(source, range.start);
        while lexer.offset < range.end {
            let token = lexer.next()?;
            if token.range.end > range.end || token.error.is_some() {
                return None;
            }
            p.push_token(token);
        }
        if p.current()? != old.leaves[node.first as usize].kind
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
        p.points = Some(Vec::new());
        match point.entry {
            Entry::Declaration(body) => {
                // Only the enclosing item list can confirm a placement error.
                if p.declaration(body).is_some() {
                    return None;
                }
            }
            Entry::Statement => p.statement(),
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
        fragment: Parser<'_>,
    ) -> Option<ParseRevision<'t>> {
        let old = &self.tree;
        let node = old.nodes[id];
        let end = node.end as usize;
        let edge = node.edge as usize;
        let new_end = node.first as usize + fragment.tree.leaves.len();
        let new_edge = id + fragment.tree.nodes.len();
        let node_count = new_edge.checked_add(old.nodes.len() - edge)?;
        if node_count >= u32::MAX as usize {
            return None;
        }
        let mut leaves = Vec::with_capacity(new_end + (old.leaves.len() - end));
        leaves.extend_from_slice(&old.leaves[..node.first as usize]);
        leaves.extend(fragment.tree.leaves);
        leaves.extend(old.leaves[end..].iter().copied().map(|mut leaf| {
            leaf.start = shifted(leaf.start, range.end, old.offset(node.end));
            leaf
        }));

        let mut nodes = Vec::with_capacity(node_count);
        nodes.extend_from_slice(&old.nodes[..id]);
        for record in &mut nodes {
            if record.edge as usize > id {
                record.end = shifted(record.end, new_end, end);
                record.edge = shifted(record.edge, new_edge, edge);
            }
        }
        nodes.extend(fragment.tree.nodes.into_iter().map(|mut record| {
            record.first += node.first;
            record.end += node.first;
            record.edge += u32::try_from(id).expect("node index fits");
            record
        }));
        nodes.extend(old.nodes[edge..].iter().copied().map(|mut record| {
            record.first = shifted(record.first, new_end, end);
            record.end = shifted(record.end, new_end, end);
            record.edge = shifted(record.edge, new_edge, edge);
            record
        }));
        let next = self.points.partition_point(|p| p.first < node.end);
        let replaced = fragment.points?;
        let mut points = Vec::with_capacity(checkpoint + replaced.len() + (self.points.len() - next));
        points.extend_from_slice(&self.points[..checkpoint]);
        points.extend(replaced.into_iter().map(|mut point| {
            point.first += node.first;
            point
        }));
        points.extend(self.points[next..].iter().copied().map(|mut point| {
            point.first = shifted(point.first, new_end, end);
            point
        }));
        Some(ParseRevision {
            tree: SyntaxTree {
                source,
                edition: old.edition,
                leaves,
                nodes,
                errors: self.retained_errors(old.offset(node.end), range.end),
            },
            points,
            reparsed: Some((node.kind, range)),
        })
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

fn shifted(index: u32, new: usize, old: usize) -> u32 {
    u32::try_from(new + (index as usize - old)).expect("shifted index fits its new array")
}
