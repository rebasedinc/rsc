//! Grammar cursor, bounded recovery, and construction of the lossless tree.

pub(crate) mod edit;
mod expr;
mod item;
mod spelling;
pub mod stream;
mod types;

use alloc::{vec, vec::Vec};
use core::ops::Range;

use crate::{
    Doc, Edition, Error, Kind, NodeKind as N, ParseDiagnostic, ParseError as E, SyntaxTree, lex,
    tree::{Leaf, Record, Shared, Table, Tables, offset},
};

// Start flattening common nesting patterns before the native stack reaches its limit.
const FLATTEN_DEPTH: usize = 24;
// A restart point of the editor keeps the depth in one byte. Each level needs at most 1 KiB in an optimized build.
const DEPTH_LIMIT: usize = 255;
const GROUP_LIMIT: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Grammar {
    Items,
    Statements,
    Expression,
    Type,
    Pattern,
    Group,
}

pub(crate) fn file<'s>(
    source: &'s [u8],
    edition: Edition,
    grammar: Grammar,
    points: Option<&mut Table<edit::Point>>,
    previous: Option<&edit::ParseRevision<'_>>,
) -> SyntaxTree<'s> {
    if source.len() >= u32::MAX as usize {
        return SyntaxTree::new(source, oversized(source.len(), edition, grammar, points.is_some()));
    }
    let mut p = Parser::new(source, edition);
    if points.is_some() {
        p.points = Some(Records::new(previous.map(|r| &r.points)));
    }
    let mut leaves = Records::new(previous.map(|r| &r.tree().tables.leaves));
    let mut lexer = lex(source, edition);
    while let Some((token, range)) = lexer.next_with_range() {
        if let Some(error) = token.error {
            p.damaged
                .push(u32::try_from(leaves.slice().len()).expect("each leaf owns at least one byte"));
            p.lexical_error(token.kind, error, range);
        }
        leaves.push_with(p.leaf(token), push_syntax);
    }
    leaves.compact();
    SyntaxTree::new(source, parse_tree(p, leaves, grammar, points))
}

/// The group already has physical tokens. A group expression is the root of the temporary tree.
pub(crate) fn group(source: &[u8], edition: Edition, leaves: Vec<Leaf>, grammar: Grammar) -> Tables {
    let p = Parser::new(source, edition);
    parse_tree(p, Records::New(leaves), grammar, None)
}

/// Parse the input of one macro as the fragments that `read` selects. Each token must belong to the result.
pub(crate) fn fragments<'s>(
    source: &'s [u8],
    edition: Edition,
    leaves: Vec<Leaf>,
    read: impl FnOnce(&mut Fragments<'_, '_>) -> Option<()>,
) -> Option<SyntaxTree<'s>> {
    let leaves = Records::New(leaves);
    let (mut nodes, errors) = {
        let mut p = Parser::new(source, edition);
        p.recover = false;
        p.tree.leaves = leaves.slice();
        p.skip_trivia();
        read(&mut Fragments(&mut p))?;
        if !p.eof() || p.overflow {
            return None;
        }
        p.end = p.len();
        p.finish(Mark { token: 0, node: 0 }, N::File);
        (p.tree.nodes, p.tree.errors)
    };
    preorder(&mut nodes);
    let tables = Tables {
        edition,
        grammar: Grammar::Group,
        nodes: Table::new(nodes, false),
        errors: Table::new(errors, false),
        leaves: leaves.finish(false),
    };
    Some(SyntaxTree::new(source, tables))
}

/// A cursor over the input of one macro. The caller selects the grammar of each part.
pub struct Fragments<'p, 's>(&'p mut Parser<'s>);

impl core::fmt::Debug for Fragments<'_, '_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Fragments")
            .field("position", &self.0.pos)
            .finish_non_exhaustive()
    }
}

impl<'s> Fragments<'_, 's> {
    /// Is there no token left?
    pub fn at_end(&self) -> bool {
        self.0.eof()
    }

    /// The next token and its spelling.
    pub fn peek(&self) -> Option<(Kind, &'s [u8])> {
        self.0.current().map(|kind| (kind, self.0.word()))
    }

    /// The spelling behind the next token. It is empty at the end.
    pub fn following(&self) -> &'s [u8] {
        self.0.following()
    }

    /// Whether the name of a named argument comes next, as in `name = value`.
    pub(crate) fn named(&self) -> bool {
        self.following() == b"=" && self.0.after_next() != b"="
    }

    /// Read this spelling, or nothing.
    pub fn eat(&mut self, spelling: &str) -> bool {
        self.0.eat(spelling.as_bytes())
    }

    /// Read one token.
    pub fn bump(&mut self) {
        self.0.bump();
    }

    /// Read one fragment. An expression can start with `_` or `const` in each edition.
    /// The cursor stays in front of a fragment with an error.
    pub fn read(&mut self, kind: stream::Fragment) -> bool {
        self.0.read(kind, None)
    }

    /// Read the tokens of a group. Each of these ranges that is one expression gets a node. The ranges are sorted.
    pub(crate) fn arguments(&mut self, ranges: &[Range<usize>]) {
        self.0.arguments(ranges);
    }
}

impl Parser<'_> {
    fn arguments(&mut self, ranges: &[Range<usize>]) {
        while !self.eof() && !self.closing() {
            let (mark, start) = (self.mark(), self.tree.offset(self.pos));
            let range = ranges.binary_search_by_key(&start, |range| range.start);
            if range.is_ok_and(|i| self.read(stream::Fragment::Expr, Some(ranges[i].end))) {
                self.finish(mark, N::Argument);
            } else if self.group_end().is_some() {
                self.bump();
                self.nested(|p| p.arguments(ranges));
                self.bump();
                self.finish(mark, N::TokenTree);
            } else {
                self.bump();
            }
        }
    }

    /// Read a fragment, up to the byte `until` when there is one. Without it, the cursor stays.
    fn read(&mut self, kind: stream::Fragment, until: Option<usize>) -> bool {
        let p = self;
        let (pos, end, depth) = (p.pos, p.end, p.depth);
        let (nodes, errors) = (p.tree.nodes.len(), p.tree.errors.len());
        p.fragment(kind);
        let whole = until.is_none_or(|until| p.tree.offset(p.end) == until);
        if whole && p.end != end && !p.halted && !p.overflow && !p.rejected_since(errors) {
            return true;
        }
        (p.pos, p.end, p.depth) = (pos, end, depth);
        (p.halted, p.overflow) = (false, false);
        p.tree.nodes.truncate(nodes);
        p.tree.errors.truncate(errors);
        false
    }
}

fn parse_tree(
    parser: Parser<'_>,
    leaves: Records<Leaf>,
    grammar: Grammar,
    points: Option<&mut Table<edit::Point>>,
) -> Tables {
    let source = parser.tree.source;
    let mut p = parser;
    p.tree.leaves = leaves.slice();
    p.skip_trivia();
    let root = Mark { token: 0, node: 0 };
    match grammar {
        Grammar::Items => p.items(false),
        Grammar::Statements => {
            p.scope = Scope::Block;
            p.statements();
        }
        Grammar::Expression | Grammar::Group => _ = p.expr(),
        Grammar::Type => p.ty(),
        Grammar::Pattern => p.pattern(true),
    }
    if grammar != Grammar::Items && !p.eof() {
        let rest = p.mark();
        p.diagnostic(E::Expected(match grammar {
            Grammar::Statements => "end of statements",
            Grammar::Type => "end of type",
            Grammar::Pattern => "end of pattern",
            _ => "end of expression",
        }));
        p.end = p.len();
        p.finish(rest, N::Error);
    }
    if grammar != Grammar::Group || !p.tree.errors.is_empty() {
        p.end = p.len();
        p.finish(root, N::File);
    }
    if p.overflow || p.tree.nodes.len().saturating_add(p.damaged.len()) >= u32::MAX as usize {
        return oversized(source.len(), p.edition, grammar, p.points.is_some());
    }
    p.check_delimiters();
    preorder(&mut p.tree.nodes);
    if !p.damaged.is_empty() {
        lexical_error_nodes(&mut p.tree.nodes, &p.damaged);
    }
    drop(p.damaged);
    p.tree.nodes.shrink_to_fit();
    if !p.tree.errors.is_sorted_by_key(|d| d.range.start) {
        p.tree.errors.sort_by_key(|d| d.range.start);
    }
    p.tree.errors.shrink_to_fit();
    let shared = p.points.is_some() || p.stream.is_some();
    if let Some(points) = points {
        let mut entries = p.points.expect("an editable parse records grammar entries");
        entries.compact();
        *points = entries.finish(true);
    }
    Tables {
        edition: p.edition,
        grammar,
        nodes: Table::new(p.tree.nodes, shared),
        errors: Table::new(p.tree.errors, shared),
        leaves: leaves.finish(shared),
    }
}

fn oversized(length: usize, edition: Edition, grammar: Grammar, editable: bool) -> Tables {
    let root = Record {
        first: 0,
        end: 1,
        edge: 2,
        kind: N::File,
    };
    let invalid = Leaf {
        start: 0,
        kind: Kind::Invalid,
    };
    let error = ParseDiagnostic {
        reason: E::SizeLimit,
        range: 0..length,
    };
    Tables {
        edition,
        grammar,
        leaves: Table::new(vec![invalid], editable),
        nodes: Table::new(vec![root, Record { kind: N::Error, ..root }], editable),
        errors: Table::new(vec![error], editable),
    }
}

// Tokens and restart points arrive in source order. Keep a matching prefix in its original
// table until the first difference. A shorter input can also finish inside the old table.
enum Records<T> {
    New(Vec<T>),
    Prefix(Shared<Vec<T>>, usize),
}

impl<T: Copy + Eq> Records<T> {
    fn new(previous: Option<&Table<T>>) -> Self {
        match previous {
            Some(Table::Editable(records)) => Self::Prefix(records.clone(), 0),
            _ => Self::New(Vec::new()),
        }
    }

    fn slice(&self) -> &[T] {
        match self {
            Self::New(data) => data,
            Self::Prefix(old, len) => &old[..*len],
        }
    }

    fn push_with(&mut self, record: T, append: impl Fn(&mut Vec<T>, T)) {
        match self {
            Self::New(data) => append(data, record),
            Self::Prefix(old, len) if old.get(*len) == Some(&record) => *len += 1,
            Self::Prefix(old, len) => {
                let mut data = Vec::new();
                for &previous in &old[..*len] {
                    append(&mut data, previous);
                }
                append(&mut data, record);
                *self = Self::New(data);
            }
        }
    }

    fn compact(&mut self) {
        if let Self::New(data) = self {
            data.shrink_to_fit();
        }
    }

    fn into_vec(self) -> Vec<T> {
        match self {
            Self::New(data) => data,
            Self::Prefix(old, len) => old[..len].to_vec(),
        }
    }

    fn finish(self, editable: bool) -> Table<T> {
        match self {
            Self::Prefix(old, len) if len == old.len() => Table::Editable(old),
            other => Table::new(other.into_vec(), editable),
        }
    }
}

/// Requests at least 16 more records. Larger buffers grow by one fifth of their length.
fn push_syntax<T>(records: &mut Vec<T>, value: T) {
    if records.len() == records.capacity() {
        records.reserve_exact((records.len() / 5).max(16));
    }
    records.push(value);
}

/// Reads parents before their rightmost child. Backward writes touch only records already read.
fn preorder(nodes: &mut [Record]) {
    let mut parents: Vec<(Record, u32)> = Vec::new();
    let mut write = nodes.len();
    for read in (0..nodes.len()).rev() {
        let mut node = nodes[read];
        let end = u32::try_from(write).expect("subtree fits the index space");
        if node.edge as usize != read {
            push_syntax(&mut parents, (node, end));
            continue;
        }
        node.edge = end;
        write -= 1;
        nodes[write] = node;
        while let Some(&(mut parent, end)) = parents.last() {
            if parent.edge as usize != read {
                break;
            }
            parents.pop();
            parent.edge = end;
            write -= 1;
            nodes[write] = parent;
        }
    }
    assert!(parents.is_empty() && write == 0);
}

/// Places damaged tokens under their innermost node, including tokens inside trivia and macro bodies.
fn lexical_error_nodes(nodes: &mut Vec<Record>, damaged: &[u32]) {
    let count = nodes.len();
    nodes.reserve_exact(damaged.len());
    nodes.resize(count + damaged.len(), nodes[0]);
    nodes.copy_within(..count, damaged.len());
    let mut written = 0;
    let mut open: Vec<(usize, usize)> = Vec::new();
    let mut tokens = damaged.iter().copied().peekable();
    let mut emit = |out: &mut [Record], written: &mut usize, end: u32, covered: bool| {
        while let Some(token) = tokens.next_if(|&i| i < end) {
            if !covered {
                let next = u32::try_from(*written + 1).expect("combined node count fits");
                out[*written] = Record {
                    first: token,
                    end: token + 1,
                    edge: next,
                    kind: N::Error,
                };
                *written += 1;
            }
        }
    };
    for index in 0..=count {
        while let Some(&(end, dest)) = open.last() {
            if end != index {
                break;
            }
            let node = nodes[dest];
            emit(nodes, &mut written, node.end, node.kind == N::Error);
            nodes[dest].edge = u32::try_from(written).expect("combined node count fits");
            open.pop();
        }
        if index < count {
            let node = nodes[index + damaged.len()];
            emit(nodes, &mut written, node.first, false);
            open.push((node.edge as usize, written));
            nodes[written] = node;
            written += 1;
        }
    }
    nodes.truncate(written);
}

#[derive(Clone, Copy)]
struct Mark {
    token: u32,
    node: u32,
}

// A missing generic parameter belongs to the first attribute. Other missing owners use the last.
struct Attributes {
    first_end: u32,
    last_start: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Scope {
    File,
    Module,
    Trait,
    Impl,
    Foreign,
    Block,
}

// The grammar reads a complete token slice and builds the nodes and diagnostics.
struct Buffers<'s> {
    source: &'s [u8],
    leaves: &'s [Leaf],
    nodes: Vec<Record>,
    errors: Vec<ParseDiagnostic>,
}

impl Buffers<'_> {
    fn offset(&self, index: u32) -> usize {
        offset(self.leaves, self.source.len(), index)
    }
}

struct Parser<'s> {
    stream: Option<&'s stream::TokenBuffer>,
    points: Option<Records<edit::Point>>,
    scope: Scope,
    in_condition: bool,
    in_generic_bound: bool,
    chain_allowed: bool,
    /// Read `expr->field` with a diagnostic.
    recover: bool,
    tree: Buffers<'s>,
    damaged: Vec<u32>,
    edition: Edition,
    pos: u32,
    end: u32,
    depth: usize,
    overflow: bool,
    halted: bool,
}

enum Visibility {
    Item,
    NamedField,
    TupleField,
}

impl<'s> Parser<'s> {
    fn new(source: &'s [u8], edition: Edition) -> Self {
        Self {
            stream: None,
            points: None,
            damaged: Vec::new(),
            tree: Buffers {
                source,
                leaves: &[],
                nodes: Vec::new(),
                errors: Vec::new(),
            },
            edition,
            scope: Scope::File,
            in_condition: false,
            in_generic_bound: false,
            chain_allowed: edition >= Edition::E2024,
            recover: true,
            pos: 0,
            end: 0,
            depth: 0,
            overflow: false,
            halted: false,
        }
    }

    // Token boundaries belong to the lexer. A diagnostic may join or narrow those spans.
    fn lexical_error(&mut self, kind: Kind, mut error: Error, mut range: core::ops::Range<usize>) {
        let source = self.tree.source;
        match error {
            Error::UnknownCharacter => {
                if let Some(last) = self.tree.errors.last_mut()
                    && last.reason == E::Lexical(error)
                    && last.range.end == range.start
                    && source[last.range.clone()].starts_with(&source[range.clone()])
                {
                    last.range.end = range.end;
                    return;
                }
            }
            Error::CharacterLength if kind == Kind::RawLifetime && source.get(range.end) == Some(&b'\'') => {
                range.end += 1
            }
            Error::InvalidLifetime => {
                if !source[range.start + 1].is_ascii_digit() {
                    // As with an ordinary identifier, the compiler checks emoji after parsing.
                    error = Error::InvalidIdentifier;
                } else if range.len() > 2 {
                    range = range.start + 1..range.start + 2;
                }
            }
            _ => {}
        }
        self.tree.errors.push(ParseDiagnostic {
            range,
            reason: E::Lexical(error),
        });
    }

    fn leaf(&mut self, token: crate::Token) -> Leaf {
        let start = u32::try_from(token.range.start).expect("source fits in a 32-bit offset");
        let feature = match token.kind {
            Kind::ForcedKeyword => Some("forced_keywords"),
            Kind::Frontmatter => Some("frontmatter"),
            _ => None,
        };
        if let Some(feature) = feature {
            self.tree.errors.push(ParseDiagnostic {
                range: token.range,
                reason: E::RequiresFeature(feature),
            });
        }
        Leaf {
            start,
            kind: token.kind,
        }
    }

    fn len(&self) -> u32 {
        u32::try_from(self.tree.leaves.len()).expect("each leaf owns at least one byte")
    }
    fn eof(&self) -> bool {
        self.pos == self.len()
    }
    fn mark(&self) -> Mark {
        Mark {
            token: self.pos,
            node: u32::try_from(self.tree.nodes.len()).expect("node limit at insertion"),
        }
    }
    fn finish(&mut self, mark: Mark, kind: N) {
        if self.tree.nodes.len() >= u32::MAX as usize - 1 {
            self.overflow = true;
            self.pos = self.len();
            return;
        }
        let (before, children) = self.tree.nodes.split_at(mark.node as usize);
        debug_assert!(
            before.last().is_none_or(|n| n.end <= mark.token),
            "nodes keep the source order"
        );
        let last_child = children.last().map_or(mark.token, |n| n.end);
        push_syntax(
            &mut self.tree.nodes,
            Record {
                first: mark.token,
                end: self.end.max(last_child),
                edge: mark.node,
                kind,
            },
        );
    }
    fn token_origin(&self) -> Option<stream::Origin> {
        let stream = self.stream?;
        let at = self.tree.offset(self.pos);
        stream.origin(stream.indices(at..at + 1).next()?)
    }
    fn token_edition(&self) -> Edition {
        self.token_origin().map_or(self.edition, |origin| origin.edition)
    }
    fn current(&self) -> Option<Kind> {
        self.kind_at(self.pos)
    }
    fn kind_at(&self, index: u32) -> Option<Kind> {
        self.tree.leaves.get(index as usize).map(|leaf| leaf.kind)
    }
    fn trivia(kind: Kind) -> bool {
        matches!(
            kind,
            Kind::Bom
                | Kind::Shebang
                | Kind::Frontmatter
                | Kind::Whitespace
                | Kind::LineComment(Doc::None)
                | Kind::BlockComment(Doc::None)
        )
    }
    fn significant(&self, mut at: u32) -> u32 {
        while self.tree.leaves.get(at as usize).is_some_and(|l| Self::trivia(l.kind)) {
            at += 1;
        }
        at
    }
    fn skip_trivia(&mut self) {
        self.pos = self.significant(self.pos);
    }
    fn word_at(&self, i: u32) -> &'s [u8] {
        let [leaf, rest @ ..] = self.tree.leaves.get(i as usize..).unwrap_or_default() else {
            return &[];
        };
        let start = leaf.start as usize + if leaf.kind == Kind::ForcedKeyword { 2 } else { 0 };
        let end = rest.first().map_or(self.tree.source.len(), |next| next.start as usize);
        &self.tree.source[start..end]
    }
    fn word(&self) -> &'s [u8] {
        self.word_at(self.pos)
    }
    fn after_next(&self) -> &'s [u8] {
        let next = self.significant(self.pos.saturating_add(1));
        self.word_at(self.significant(next.saturating_add(1)))
    }
    fn following(&self) -> &'s [u8] {
        self.word_at(self.significant(self.pos.saturating_add(1)))
    }
    // Literal grammar tokens let the compiler resolve punctuation checks at the call site.
    #[inline(always)]
    fn matched_tokens(&self, spelling: &[u8]) -> u32 {
        let Some((&first, rest)) = spelling.split_first() else {
            return 0;
        };
        if !crate::scan::punctuation(first) {
            return u32::from(self.word() == spelling);
        }
        if self.current() != Some(Kind::Punct(first)) {
            return 0;
        }
        if rest.is_empty() { 1 } else { self.joint_tokens(rest) }
    }

    fn joint_tokens(&self, rest: &[u8]) -> u32 {
        let following = &self.tree.leaves[self.pos as usize + 1..];
        if following.len() < rest.len()
            || !following
                .iter()
                .zip(rest)
                .all(|(leaf, &byte)| leaf.kind == Kind::Punct(byte))
        {
            return 0;
        }
        u32::try_from(rest.len() + 1).expect("grammar punctuation fits")
    }
    #[inline(always)]
    fn at(&self, spelling: &[u8]) -> bool {
        self.matched_tokens(spelling) != 0
    }
    fn advance(&mut self, count: u32) {
        self.end = self.pos + count;
        self.pos = self.significant(self.end);
    }
    fn bump(&mut self) {
        if !self.eof() {
            self.advance(1);
        }
    }
    #[inline(always)]
    fn eat(&mut self, word: &[u8]) -> bool {
        let count = self.matched_tokens(word);
        if count == 0 {
            return false;
        }
        self.advance(count);
        true
    }
    fn expect(&mut self, spelling: &'static str) -> bool {
        if self.eat(spelling.as_bytes()) {
            true
        } else {
            self.missing(spelling);
            false
        }
    }
    fn diagnostic(&mut self, reason: E) {
        if matches!(reason, E::Expected(_)) && matches!(self.current(), Some(Kind::Punct(_))) {
            self.diagnostic_span(self.pos, self.pos + self.unexpected_punctuation(), reason);
        } else {
            self.diagnostic_at(self.pos, reason);
        }
    }
    fn diagnostic_at(&mut self, token: u32, reason: E) {
        self.diagnostic_span(token, token.saturating_add(1), reason);
    }
    fn diagnostic_span(&mut self, first: u32, end: u32, reason: E) {
        if self.halted {
            return;
        }
        self.tree.errors.push(ParseDiagnostic {
            range: self.tree.offset(first)..self.tree.offset(end),
            reason,
        });
    }
    fn rejected_since(&self, previous: usize) -> bool {
        self.tree.errors[previous..].iter().any(ParseDiagnostic::rejects_parse)
    }
    // Point to the insertion before any trailing whitespace or comments.
    fn missing_after(&mut self, expected: &'static str) {
        if self.halted {
            return;
        }
        self.diagnostic_span(self.end, self.end, E::Expected(expected));
        // An insertion inside the previous node can already own that trivia.
        let token = self.tree.nodes.last().map_or(self.end, |n| n.end.max(self.end));
        self.finish(Mark { token, ..self.mark() }, N::Error);
    }
    fn missing(&mut self, expected: &'static str) {
        if self.halted {
            return;
        }
        // A dangling prefix owns the error at EOF, even when trivia follows the prefix.
        let previous = self.end.saturating_sub(1);
        // A macro fragment ends at the argument boundary. Keep that insertion point.
        let dangling = self.stream.is_none()
            && self.eof()
            && self.end != 0
            && match expected {
                "expression" => matches!(self.word_at(previous), b"=" | b"+" | b"-" | b"/" | b"*"),
                "{" => self.word_at(previous) == b")",
                "[" => matches!(self.word_at(previous), b"#" | b"!"),
                "macro delimiter" => self.word_at(previous) == b"!",
                ">" => self.name_at(previous),
                _ => false,
            };
        if dangling {
            self.diagnostic_at(previous, E::Expected(expected));
        } else {
            self.diagnostic(E::Expected(expected));
        }
        self.finish(self.mark(), N::Error);
    }
    fn recover(&mut self, expected: &'static str) {
        let m = self.mark();
        self.diagnostic(E::Expected(expected));
        self.bump();
        self.finish(m, N::Error);
    }
    fn nested(&mut self, f: impl FnOnce(&mut Self)) {
        if self.depth < DEPTH_LIMIT {
            self.depth += 1;
            f(self);
            self.depth -= 1;
        } else {
            self.stop_depth();
        }
    }
    fn stop_depth(&mut self) {
        if !self.eof() {
            let mark = self.mark();
            self.diagnostic(E::DepthLimit);
            self.pos = self.len();
            self.end = self.pos;
            self.finish(mark, N::Error);
            self.halted = true;
        }
    }
    fn outer_operator(&self) -> Option<&'s [u8]> {
        let root = self.tree.nodes.last()?;
        let mut next = self.tree.nodes.len() - 1;
        while next > root.edge as usize {
            let child = &self.tree.nodes[next - 1];
            if child.kind == N::Operator {
                return Some(&self.tree.source[self.tree.offset(child.first)..self.tree.offset(child.end)]);
            }
            next = child.edge as usize;
        }
        None
    }

    fn literal(&self) -> bool {
        matches!(self.current(), Some(Kind::Literal(_))) || matches!(self.word(), b"true" | b"false")
    }
    fn name(&self) -> bool {
        self.name_at(self.pos)
    }
    fn name_at(&self, index: u32) -> bool {
        matches!(self.kind_at(index), Some(Kind::Ident | Kind::RawIdent))
    }
    fn path_start(&self) -> bool {
        self.name() || matches!(self.word(), b"self" | b"Self" | b"super" | b"crate" | b"$") || self.at(b"::")
    }
    fn take_name(&mut self) -> bool {
        if self.name() {
            self.bump();
            true
        } else {
            self.missing("identifier");
            false
        }
    }
    fn lifetime(&self) -> bool {
        matches!(self.current(), Some(Kind::Lifetime | Kind::RawLifetime))
    }
    fn take_lifetime(&mut self) {
        let word = self.word();
        if self.current() == Some(Kind::Lifetime)
            && word != b"'static"
            && lex(&word[1..], self.edition)
                .next()
                .is_some_and(|t| t.kind == Kind::Keyword)
        {
            self.missing("lifetime name");
        }
        self.bump();
    }
    fn pin_mut(&mut self) {
        if self.at(b"pin") && matches!(self.following(), b"const" | b"mut") {
            self.unstable("pin_ergonomics");
            self.bump();
            self.bump();
        } else {
            self.eat(b"mut");
        }
    }
    fn internal_syntax(&mut self) {
        let form = self.word();
        // The compiler writes the result of a formatting operation, so it has no gate.
        if matches!(form, b"format_args" | b"format_args_nl") {
            self.bump();
            if self.expect("(") {
                self.list(")", |p| {
                    let argument = p.mark();
                    let named = p.format_name().is_some();
                    p.expr();
                    // A keyword can be the name. It must not look like a part of the call.
                    if named {
                        p.finish(argument, N::Field);
                    }
                });
            }
            return;
        }
        self.unstable("internal_syntax");
        self.bump();
        if !self.expect("(") {
            return;
        }
        match form {
            b"offset_of" | b"field_of" => {
                self.ty();
                self.expect(",");
                loop {
                    self.field_boundaries();
                    if matches!(self.current(), Some(Kind::Literal(_))) {
                        self.tuple_index();
                    } else {
                        self.take_name();
                    }
                    self.field_boundaries();
                    if !self.eat(b".") {
                        break;
                    }
                }
                self.eat(b",");
            }
            b"pattern_type" => {
                self.ty();
                self.expect("is");
                if self.eat(b"!") {
                    self.expect("null");
                } else {
                    self.pattern(true);
                }
            }
            b"view_type" => {
                self.ty();
                self.expect(".");
                if self.expect("{") {
                    self.list("}", |p| {
                        p.take_name();
                    });
                }
            }
            _ => {
                self.expr();
                if form == b"type_ascribe" {
                    self.expect(",");
                    self.ty();
                } else if matches!(form, b"wrap_binder" | b"unwrap_binder") && self.eat(b",") {
                    self.ty();
                }
            }
        }
        self.expect(")");
    }

    // `name =` before a format argument. The compiler accepts each keyword and `_` as a name.
    fn format_name(&mut self) -> Option<&'s str> {
        let name = matches!(
            self.current(),
            Some(Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Punct(b'_'))
        );
        if !name || self.following() != b"=" || matches!(self.after_next(), b"=" | b">") {
            return None;
        }
        let name = core::str::from_utf8(self.word()).ok()?;
        self.bump();
        self.bump();
        Some(name.strip_prefix("r#").unwrap_or(name))
    }

    // Expression captures preserve precedence elsewhere. A field path reads the original names
    // and dots through those boundaries. A written parenthesis still ends the path.
    fn field_boundaries(&mut self) {
        while !self.eof() && self.captured() {
            self.bump();
        }
    }

    // A side of the invisible group of a captured expression.
    fn captured(&self) -> bool {
        use stream::{Fragment, Invisible};
        matches!(
            self.token_origin().and_then(|o| o.invisible),
            Some((Invisible::MetaVar(Fragment::Expr | Fragment::Expr2021), _))
        )
    }

    fn abi_literal(&mut self) {
        if matches!(
            self.current(),
            Some(Kind::Literal(crate::Literal::Str | crate::Literal::RawStr))
        ) {
            let spelling = self.word();
            if spelling
                .iter()
                .rposition(|&b| b == b'"')
                .is_some_and(|end| !spelling[end + 1..].iter().all(|&b| b == b'#'))
            {
                self.missing("unsuffixed ABI string");
            }
            self.bump();
        }
    }
    fn tuple_index(&mut self) {
        let word = self.word();
        if !word.iter().all(|b| b.is_ascii_digit() || *b == b'.') {
            self.missing("unsuffixed tuple index");
        }
        self.bump();
    }
    // Recovery can resume in a later call before the parser sees the mismatched closer.
    // Check the original token stream only after a grammar failure. Macros report their own delimiters.
    fn check_delimiters(&mut self) {
        if self.halted || !self.damaged.is_empty() {
            return;
        }
        let Some(first) = self
            .tree
            .errors
            .iter()
            .filter(|d| matches!(d.reason, E::Expected(_)))
            .min_by_key(|d| d.range.start)
        else {
            return;
        };
        let mut stack = Vec::new();
        let mut counts = [0usize; 3];
        let mut unmatched = None;
        let mut before_brace = None;
        for (i, leaf) in self.tree.leaves.iter().enumerate() {
            let Kind::Punct(c) = leaf.kind else { continue };
            let group = match c {
                b'(' | b')' => 0,
                b'[' | b']' => 1,
                b'{' | b'}' => 2,
                _ => continue,
            };
            if matches!(c, b'(' | b'[' | b'{') {
                if stack.len() == GROUP_LIMIT {
                    return;
                }
                counts[group] += 1;
                push_syntax(&mut stack, (group, i));
                continue;
            }
            if stack.is_empty() {
                // An unfinished group at a block boundary takes precedence over a later stray closer.
                unmatched = Some(before_brace.unwrap_or(i));
                break;
            }
            // Reuse the closer for its enclosing group. Counts keep the scan linear.
            while let Some((open, index)) = stack.pop() {
                counts[open] -= 1;
                if open == group {
                    break;
                }
                unmatched.get_or_insert(index);
                if counts[group] == 0 {
                    break;
                }
                if c == b'}' {
                    before_brace.get_or_insert(index);
                }
            }
        }
        if let Some(index) = unmatched.or_else(|| (!stack.is_empty()).then_some(self.tree.leaves.len())) {
            let token = u32::try_from(index).expect("each leaf owns at least one byte");
            let offset = self.tree.offset(token);
            let mut report = first.range.start != offset;
            for error in self.tree.errors.iter().filter(|e| e.reason == E::Delimiter) {
                if error.range.start == offset {
                    return;
                }
                report = true;
            }
            if report {
                self.diagnostic_at(token, E::Delimiter);
            }
        }
    }

    fn group_end(&self) -> Option<&'static str> {
        match self.word() {
            b"(" => Some(")"),
            b"[" => Some("]"),
            b"{" => Some("}"),
            _ => None,
        }
    }
    fn closing(&self) -> bool {
        matches!(self.word(), b")" | b"]" | b"}")
    }
    fn has_damage(&self, start: u32, end: u32) -> bool {
        let first = self.damaged.partition_point(|&token| token < start);
        self.damaged.get(first).is_some_and(|&token| token < end)
    }
    // Only a balanced group can support a diagnostic about the entire invocation.
    fn token_tree(&mut self) -> bool {
        self.record(edit::Entry::Tokens);
        let m = self.mark();
        let Some(end) = self.group_end() else {
            self.missing("macro delimiter");
            return false;
        };
        self.bump();
        let mut balanced = true;
        self.nested(|p| {
            // Keep each forwarded operand's node without charging it to the source depth.
            let mut invisible = Vec::new();
            while !p.eof() {
                if matches!(p.current(), Some(Kind::Punct(b'(' | b')')))
                    && let Some((_, open)) = p.token_origin().and_then(|o| o.invisible)
                {
                    if open {
                        // Recovery can cross a written delimiter and leave a marker on this stack.
                        if invisible.len() == GROUP_LIMIT {
                            p.stop_depth();
                            break;
                        }
                        invisible.push(p.mark());
                        p.bump();
                    } else if let Some(mark) = invisible.pop() {
                        p.bump();
                        p.finish(mark, N::TokenTree);
                    } else {
                        break;
                    }
                } else if p.closing() {
                    break;
                } else if p.group_end().is_some() {
                    balanced &= p.token_tree();
                } else {
                    p.bump();
                }
            }
            if let Some(mark) = invisible.first() {
                p.diagnostic_at(mark.token, E::Delimiter);
                balanced = false;
            }
        });
        if !self.eat(end.as_bytes()) {
            if balanced {
                // A broken literal can swallow a closing delimiter. Do not blame its opener.
                let damaged = self.has_damage(m.token, self.pos);
                self.diagnostic_at(if self.eof() || damaged { self.pos } else { m.token }, E::Delimiter);
            }
            self.finish(self.mark(), N::Error);
            balanced = false;
        }
        self.finish(m, N::TokenTree);
        balanced
    }
    fn inner_attr(&self) -> bool {
        matches!(
            self.current(),
            Some(Kind::BlockComment(Doc::Inner) | Kind::LineComment(Doc::Inner))
        ) || self.at(b"#") && self.following() == b"!"
    }
    fn inner_attrs(&mut self) {
        while self.inner_attr() {
            self.attribute();
        }
    }
    // Only a grammar entry can start a conflict. Keep macro input and nested type arguments opaque here.
    fn conflict_marker(&mut self) {
        if !self.at(b"<<<<<<<") {
            return;
        }
        let offset = self.tree.offset(self.pos);
        if offset != 0 && self.tree.source[offset - 1] != b'\n' {
            return;
        }
        let start = self.mark();
        let mut end = self.pos + 7;
        while self.word_at(end) == b"<" {
            end += 1;
        }
        self.diagnostic_span(self.pos, end, E::Expected("source without a merge conflict"));
        self.advance(end - self.pos);
        self.finish(start, N::Error);
    }
    fn attr_start(&self) -> bool {
        self.at(b"#") || matches!(self.current(), Some(Kind::BlockComment(_) | Kind::LineComment(_)))
    }
    fn attrs(&mut self) -> Option<Attributes> {
        let previous = self.tree.errors.len();
        let mut first_end = None;
        let mut last_start = self.pos;
        while self.attr_start() {
            last_start = self.pos;
            let inner = self.inner_attr();
            let errors = self.tree.errors.len();
            self.attribute();
            if inner && !self.rejected_since(errors) {
                self.attribute_error(last_start, self.end, "outer attribute");
            }
            first_end.get_or_insert(self.end);
        }
        let first_end = first_end?;
        (!self.rejected_since(previous)).then_some(Attributes { first_end, last_start })
    }
    fn attribute_error(&mut self, start: u32, end: u32, expected: &'static str) {
        // A whole attribute span would hide an earlier lexical defect inside it.
        if self.has_damage(start, end) {
            self.diagnostic(E::Expected(expected));
        } else {
            self.diagnostic_span(start, end, E::Expected(expected));
        }
    }
    fn reject_attrs(&mut self, expected: &'static str) {
        let start = self.pos;
        if self.attrs().is_some() {
            self.attribute_error(start, self.end, expected);
        }
    }
    fn attribute(&mut self) {
        let m = self.mark();
        if self.eat(b"#") {
            self.eat(b"!");
            if self.expect("[") {
                self.nested(|p| {
                    if p.eat(b"unsafe") {
                        if p.expect("(") {
                            p.attribute_item();
                            p.expect(")");
                        }
                    } else {
                        p.attribute_item();
                    }
                    if !p.at(b"]") {
                        p.missing("end of attribute");
                    }
                    while !p.eof() && !p.closing() {
                        if p.group_end().is_some() {
                            p.token_tree();
                        } else {
                            p.bump();
                        }
                    }
                    p.expect("]");
                });
            }
        } else {
            self.bump();
        }
        self.finish(m, N::Attribute);
    }
    fn attribute_item(&mut self) {
        if self.path_start() {
            self.path(false);
        } else {
            self.missing("attribute path");
        }
        // A macro can match a longer operator after the attribute item, such as an arrow.
        if !self.at(b"==") && !self.at(b"=>") && self.eat(b"=") {
            self.expr();
        } else if self.group_end().is_some() {
            self.token_tree();
        }
    }
    fn macro_bang(&mut self) -> bool {
        !self.at(b"!=") && self.eat(b"!")
    }
    fn visibility(&mut self, site: Visibility) {
        if self.at(b"pub") {
            let m = self.mark();
            self.bump();
            // In a tuple field the parenthesized path can be the type after unrestricted pub.
            if self.at(b"(")
                && (self.following() == b"in"
                    || match site {
                        Visibility::NamedField => true,
                        Visibility::TupleField => {
                            matches!(self.following(), b"self" | b"super" | b"crate") && self.after_next() == b")"
                        }
                        // A bare pub (name) can precede an independent declaration.
                        Visibility::Item => {
                            matches!(self.following(), b"self" | b"super" | b"crate") || self.after_next() != b")"
                        }
                    })
            {
                self.restriction();
            }
            self.finish(m, N::Visibility);
        }
    }
    fn restriction(&mut self) {
        if self.eat(b"(") {
            if self.eat(b"in") {
                self.path(false);
            } else if self.path_start() {
                let start = self.pos;
                let simple = matches!(self.word(), b"self" | b"super" | b"crate");
                self.eat(b"::");
                loop {
                    if !self.name() && !matches!(self.word(), b"self" | b"Self" | b"super" | b"crate") {
                        self.missing("visibility scope");
                        break;
                    }
                    self.bump();
                    if !self.eat(b"::") {
                        if self.at(b")") && (!simple || self.end != start + 1) {
                            self.diagnostic_span(start, self.end, E::Expected("in before a visibility path"));
                        }
                        break;
                    }
                }
            } else {
                self.missing("visibility scope");
            }
            self.expect(")");
        }
    }
    fn list<T>(&mut self, end: &'static str, mut element: impl FnMut(&mut Self) -> T) {
        while !self.eof() && !self.closing() && !self.at(end.as_bytes()) {
            let before = self.pos;
            element(self);
            if self.pos == before {
                self.recover("list element");
            }
            if !self.eat(b",") {
                break;
            }
        }
        self.expect(end);
    }
    fn unstable(&mut self, feature: &'static str) {
        self.diagnostic(E::RequiresFeature(feature));
    }
}
