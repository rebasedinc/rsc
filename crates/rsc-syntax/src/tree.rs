//! A lossless syntax tree over borrowed source bytes.

#[cfg(not(target_has_atomic = "ptr"))]
pub(crate) use alloc::rc::Rc as Shared;
#[cfg(target_has_atomic = "ptr")]
pub(crate) use alloc::sync::Arc as Shared;
use alloc::vec::Vec;
use core::ops::Range;

use crate::{Edition, Error, Kind};

/// The grammatical role of a source region.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum NodeKind {
    /// A complete source file.
    File,
    /// An item declaration.
    Item,
    /// An outer or inner attribute.
    Attribute,
    /// A visibility restriction.
    Visibility,
    /// A generic parameter or argument list.
    Generics,
    /// The declared name of a type parameter. Excludes lifetimes, const parameters and type arguments.
    TypeParameter,
    /// A declared lifetime. Excludes lifetime arguments and references in bounds.
    LifetimeParameter,
    /// A where clause.
    Where,
    /// A function parameter or closure parameter.
    Parameter,
    /// A field or variant declaration, or a named argument of an expanded format call.
    Field,
    /// A block of statements.
    Block,
    /// A statement.
    Statement,
    /// A path, including its type arguments.
    Path,
    /// A type.
    Type,
    /// A pattern.
    Pattern,
    /// One named or numbered field in a struct pattern, or its final rest.
    PatternField,
    /// A literal expression.
    Literal,
    /// A prefix expression.
    Prefix,
    /// An expression with a binary or assignment operator.
    Binary,
    /// A range expression.
    Range,
    /// A call, index, field, await, or question mark expression.
    Postfix,
    /// A parenthesized, tuple, array, or struct expression.
    Aggregate,
    /// A control flow expression or closure.
    Expression,
    /// A let expression in a condition.
    Let,
    /// A conjunction containing a let expression.
    LetChain,
    /// The condition of an if expression, while loop, or match guard.
    Condition,
    /// An expression operator with its original spelling.
    Operator,
    /// A macro token tree with its delimiters.
    TokenTree,
    /// An expression in a token tree that the expansion of the macro uses as one expression. The other tokens of the group
    /// keep no meaning.
    Argument,
    /// Source consumed during recovery, or a missing element.
    Error,
}

/// The reason for a syntax diagnostic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseError {
    /// A lexical error from the source token.
    Lexical(Error),
    /// The grammar requires the named element here.
    Expected(&'static str),
    /// The closing delimiter does not match the opening delimiter.
    Delimiter,
    /// Source nesting exceeds the parser's depth budget.
    DepthLimit,
    /// The tree exceeds its 32-bit index space.
    SizeLimit,
    /// The grammar construct needs the named unstable feature.
    RequiresFeature(&'static str),
}

/// The first-class reason and physical byte range of a syntax diagnostic.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseDiagnostic {
    /// The cause.
    pub reason: ParseError,
    /// The range in the original bytes.
    pub range: Range<usize>,
}

impl ParseDiagnostic {
    /// A gate on the expanded item. A discarded capture or an inactive item does not require this feature.
    pub fn post_expansion_feature(&self) -> Option<&'static str> {
        match self.reason {
            ParseError::RequiresFeature(name @ "negative_impls") => Some(name),
            _ => None,
        }
    }

    /// Rust holds numeric lifetime errors and missing item types until ordinary errors have been emitted.
    /// Missing item types are insertion points. A malformed type keeps its immediate error.
    pub fn is_deferred(&self) -> bool {
        matches!(self.reason, ParseError::Lexical(Error::InvalidLifetime))
            || self.range.is_empty() && matches!(self.reason, ParseError::Expected("type annotation" | "type"))
    }

    /// Returns whether the pinned crate-root parse rejects this diagnostic.
    /// Feature checks and recovered emoji identifiers also reach later compiler phases.
    pub fn rejects_parse(&self) -> bool {
        !matches!(
            self.reason,
            ParseError::RequiresFeature(_) | ParseError::Lexical(Error::InvalidIdentifier)
        )
    }
}

// The lexer and tree readers copy these fields by value.
#[repr(C, packed(2))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Leaf {
    pub(crate) start: u32,
    pub(crate) kind: Kind,
}

/// During construction, edge points to the first descendant in postorder.
/// The final preorder index instead points past the last descendant.
#[repr(C, packed)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub(crate) first: u32,
    pub(crate) end: u32,
    pub(crate) edge: u32,
    pub(crate) kind: NodeKind,
}

// Each token and node in a retained tree pays these storage costs.
const _: () = assert!(size_of::<Leaf>() <= 6 && size_of::<Record>() <= 13);

/// The source, compact lexical leaves, syntax nodes, and diagnostics for one parse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SyntaxTree<'s> {
    pub(crate) source: &'s [u8],
    /// The same bytes as text. Malformed UTF-8 gives none.
    pub(crate) text: Option<&'s str>,
    pub(crate) tables: Tables,
    /// The tree is a result of [`SyntaxTree::open`].
    pub(crate) opened: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Tables {
    pub(crate) edition: Edition,
    pub(crate) grammar: crate::parser::Grammar,
    pub(crate) leaves: Table<Leaf>,
    pub(crate) nodes: Table<Record>,
    pub(crate) errors: Table<ParseDiagnostic>,
}

// Keep one-shot vectors inline. Editable trees can share each unchanged table independently.
#[derive(Clone, Debug)]
pub(crate) enum Table<T> {
    Inline(Vec<T>),
    Editable(Shared<Vec<T>>),
}

impl<T> Table<T> {
    pub(crate) fn new(data: Vec<T>, editable: bool) -> Self {
        if editable && !data.is_empty() {
            Self::Editable(Shared::new(data))
        } else {
            Self::Inline(data)
        }
    }

    fn share(&mut self) {
        if let Self::Inline(data) = self {
            *self = Self::new(core::mem::take(data), true);
        }
    }
}

impl<T> core::ops::Deref for Table<T> {
    type Target = Vec<T>;

    fn deref(&self) -> &Vec<T> {
        match self {
            Self::Inline(data) => data,
            Self::Editable(data) => data,
        }
    }
}

impl<T: PartialEq> PartialEq for Table<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: Eq> Eq for Table<T> {}

impl<'s> SyntaxTree<'s> {
    pub(crate) fn new(source: &'s [u8], tables: Tables) -> Self {
        Self {
            source,
            text: str::from_utf8(source).ok(),
            tables,
            opened: false,
        }
    }

    /// The same tree with tables that its clones share.
    #[must_use]
    pub fn shared(mut self) -> Self {
        self.tables.leaves.share();
        self.tables.nodes.share();
        self.tables.errors.share();
        self
    }

    /// The tree of tokens that all stand before the byte `end` of this source.
    fn part(&self, end: usize, leaves: Vec<Leaf>, grammar: crate::parser::Grammar) -> Self {
        let source = &self.source[..end];
        Self {
            source,
            text: self.text.and_then(|t| t.get(..end)),
            tables: crate::parser::group(source, self.edition(), leaves, grammar),
            opened: false,
        }
    }

    /// Returns the language edition used to tokenize and parse this source.
    pub fn edition(&self) -> Edition {
        self.tables.edition
    }

    /// Compare the edition and grammar entry before reusing results across edits.
    /// A file of items, an included expression and a macro group have different entries.
    pub fn same_grammar(&self, other: &SyntaxTree<'_>) -> bool {
        self.edition() == other.edition() && self.tables.grammar == other.tables.grammar
    }

    /// Returns the original bytes.
    pub fn source(&self) -> &'s [u8] {
        self.source
    }

    /// Returns the root node. It covers all input, including trailing trivia.
    pub fn root(&self) -> SyntaxNode<'_> {
        SyntaxNode { tree: self, id: 0 }
    }

    /// Parse the inside of one macro group of this tree as items, such as the selected branch of `cfg_if!`.
    /// Ranges stay offsets in this file. Return no tree for another node kind or a node of another tree.
    pub fn parse_items(&self, group: SyntaxNode<'_>) -> Option<SyntaxTree<'s>> {
        if group.kind() != NodeKind::TokenTree || !group.belongs_to(self) {
            return None;
        }
        let record = group.record();
        let close = record.end.checked_sub(1)?;
        let leaves = self
            .tables
            .leaves
            .get(record.first as usize + 1..close as usize)?
            .to_vec();
        Some(self.part(self.offset(close), leaves, crate::parser::Grammar::Items))
    }

    /// The parent of each node, by the positions of the nodes. The root has itself.
    pub fn parents(&self) -> Vec<u32> {
        let nodes = &self.tables.nodes;
        let mut parents = Vec::with_capacity(nodes.len());
        let mut at = 0;
        for (id, node) in (0..).zip(nodes.iter()) {
            while nodes[at as usize].edge <= id {
                at = parents[at as usize];
            }
            parents.push(at);
            if node.edge > id + 1 {
                at = id;
            }
        }
        parents
    }

    /// The innermost node that holds a range of the source. `parents` is that of [`Self::parents`].
    pub fn holding(&self, range: &Range<usize>, parents: &[u32]) -> Option<SyntaxNode<'_>> {
        let first = self
            .tables
            .leaves
            .partition_point(|leaf| leaf.start as usize <= range.start);
        // The last node that starts at the range or before it is in the subtree of each node that holds the range.
        let last = self.tables.nodes.partition_point(|node| (node.first as usize) < first);
        let last = SyntaxNode {
            tree: self,
            id: u32::try_from(last).ok()?.checked_sub(1)?,
        };
        core::iter::successors(Some(last), |node| node.parent(parents)).find(|node| node.range().end >= range.end)
    }

    /// Returns the diagnostics in source order, including required unstable features.
    pub fn diagnostics(&self) -> &[ParseDiagnostic] {
        &self.tables.errors
    }

    /// Returns the error that blocks parsing, or `None` if the parser accepts the input.
    /// Recovery can report an earlier error in [source order](Self::diagnostics).
    /// Within each priority, the first diagnostic wins.
    pub fn blocking_error(&self) -> Option<&ParseDiagnostic> {
        self.diagnostics().iter().filter(|d| d.rejects_parse()).min_by_key(|d| {
            (
                d.is_deferred(),
                match d.reason {
                    ParseError::SizeLimit | ParseError::DepthLimit => 0,
                    ParseError::Lexical(Error::InvalidUtf8) => 1,
                    ParseError::Lexical(_) => 2,
                    // A stray closer ends tokenization before Rust reports earlier unmatched openers.
                    ParseError::Delimiter if matches!(self.source.get(d.range.start), Some(b')' | b']' | b'}')) => 3,
                    ParseError::Delimiter => 4,
                    ParseError::Expected(_) | ParseError::RequiresFeature(_) => 5,
                },
            )
        })
    }

    #[inline]
    pub(crate) fn offset(&self, index: u32) -> usize {
        offset(&self.tables.leaves, self.source.len(), index)
    }
}

#[inline]
pub(crate) fn offset(leaves: &[Leaf], end: usize, index: u32) -> usize {
    leaves.get(index as usize).map_or(end, |leaf| leaf.start as usize)
}

/// A borrowed view of one node in the tree.
#[derive(Clone, Copy, Debug)]
pub struct SyntaxNode<'a> {
    pub(crate) tree: &'a SyntaxTree<'a>,
    pub(crate) id: u32,
}

impl<'a> SyntaxNode<'a> {
    pub(crate) fn record(self) -> Record {
        self.tree.tables.nodes[self.id as usize]
    }

    /// Whether a diagnostic starts in this node.
    pub(crate) fn damaged(self) -> bool {
        let (span, errors) = (self.range(), &self.tree.tables.errors);
        let first = errors.partition_point(|d| d.range.start < span.start);
        errors.get(first).is_some_and(|d| d.range.start < span.end)
    }

    /// Returns the node's grammatical role.
    #[inline]
    pub fn kind(self) -> NodeKind {
        self.record().kind
    }

    /// Returns the physical byte range, excluding trivia outside this node.
    #[inline]
    pub fn range(self) -> Range<usize> {
        let r = self.record();
        self.tree.offset(r.first)..self.tree.offset(r.end)
    }

    /// The position of the node in its tree, in source order, up to the position behind its last descendant.
    #[inline]
    pub fn positions(self) -> Range<u32> {
        self.id..self.record().edge
    }

    /// The node around this one, from [`SyntaxTree::parents`] of the same tree.
    #[inline]
    pub fn parent(self, parents: &[u32]) -> Option<Self> {
        let id = parents[self.id as usize];
        (id != self.id).then_some(Self { tree: self.tree, id })
    }

    /// Whether both nodes stand in one tree.
    #[inline]
    pub fn shares_tree(self, other: SyntaxNode<'_>) -> bool {
        core::ptr::eq(self.tree, other.tree)
    }

    /// The edition of this node's source file.
    pub fn edition(self) -> Edition {
        self.tree.edition()
    }

    /// Copy one top-level item into a file with item-relative positions. Keep the original grammar.
    /// Nested items, opened macros and errors need the context of the containing file.
    #[must_use]
    pub fn item_file(self) -> Option<SyntaxTree<'a>> {
        let old = &self.tree.tables;
        if self.kind() != NodeKind::Item
            || self.tree.opened
            || old.grammar != crate::parser::Grammar::Items
            || !old.errors.is_empty()
            || !self.tree.root().child_nodes().any(|n| n.id == self.id)
        {
            return None;
        }
        let item = self.record();
        let tokens = &old.leaves[item.first as usize..item.end as usize];
        let start = tokens.first()?.start;
        let leaves = tokens.iter().map(|t| Leaf {
            start: t.start - start,
            kind: t.kind,
        });
        // The file occupies row zero. Each edge points past the last descendant.
        let base = self.id - 1;
        let file = Record {
            first: 0,
            end: item.end - item.first,
            edge: item.edge - base,
            kind: NodeKind::File,
        };
        let nodes = old.nodes[self.id as usize..item.edge as usize].iter().map(|n| Record {
            first: n.first - item.first,
            end: n.end - item.first,
            edge: n.edge - base,
            kind: n.kind,
        });
        Some(SyntaxTree {
            source: self.text(),
            text: self.slice(self.range()),
            tables: Tables {
                edition: old.edition,
                grammar: old.grammar,
                leaves: Table::Inline(leaves.collect()),
                nodes: Table::Inline(core::iter::once(file).chain(nodes).collect()),
                errors: Table::Inline(Vec::new()),
            },
            opened: false,
        })
    }

    /// Borrows the original file for positions outside this node, such as the start of its line.
    pub fn source(self) -> &'a [u8] {
        self.tree.source
    }

    /// Borrows the node's exact spelling.
    #[inline]
    pub fn text(self) -> &'a [u8] {
        &self.tree.source[self.range()]
    }

    /// Borrows the text at a byte range of the original file. A file with malformed UTF-8 has none.
    #[inline]
    pub fn slice(self, range: Range<usize>) -> Option<&'a str> {
        self.tree.text?.get(range)
    }

    /// Does this node belong to this exact tree view?
    /// Two files can share syntax and still have different bindings.
    pub fn belongs_to(self, tree: &SyntaxTree<'_>) -> bool {
        core::ptr::eq(self.tree, tree)
    }

    /// Returns the original receiver of a call through a dotted member. This gives no method identity.
    // The parser wraps a member access in a second postfix node for the argument list.
    pub fn method_receiver(self) -> Option<Self> {
        if self.kind() != NodeKind::Postfix || !self.text().ends_with(b")") {
            return None;
        }
        let member = self.child_nodes().next()?;
        if member.kind() != NodeKind::Postfix {
            return None;
        }
        let mut children = member.child_nodes();
        let receiver = children.next()?;
        let op = children.next()?;
        (op.kind() == NodeKind::Operator && op.text() == b".").then_some(receiver)
    }

    /// Parse one macro group, including its delimiters, as a Rust expression. The original tree stays opaque.
    /// Return no tree on diagnostics. The offsets of the new tree are the offsets of the group in its source.
    pub fn parse_expression(self) -> Option<SyntaxTree<'a>> {
        if self.kind() != NodeKind::TokenTree || self.damaged() {
            return None;
        }
        let (span, record) = (self.range(), self.record());
        let leaves = self.tree.tables.leaves[record.first as usize..record.end as usize].to_vec();
        let expression = self.tree.part(span.end, leaves, crate::parser::Grammar::Group);
        (expression.tables.errors.is_empty() && expression.root().range() == span).then_some(expression)
    }

    /// Parse the input of one macro group, without its delimiters, as the fragments that `read` selects.
    /// The original tree stays opaque. Return no tree when `read` stops or leaves a token.
    /// Offsets start behind the opening delimiter.
    pub fn parse_fragments(
        self,
        read: impl FnOnce(&mut crate::Fragments<'_, '_>) -> Option<()>,
    ) -> Option<SyntaxTree<'a>> {
        if self.kind() != NodeKind::TokenTree || self.damaged() {
            return None;
        }
        let record = self.record();
        let leaves = self
            .tree
            .tables
            .leaves
            .get(record.first as usize..record.end as usize)?;
        let ([open, inner @ .., _], [_, text @ .., _]) = (leaves, self.text()) else {
            return None;
        };
        let mut leaves = inner.to_vec();
        for leaf in &mut leaves {
            leaf.start -= open.start + 1;
        }
        crate::parser::fragments(text, self.edition(), leaves, read)
    }

    /// Returns the token kind when this node covers exactly one physical token.
    #[inline]
    pub fn single_token(self) -> Option<Kind> {
        let r = self.record();
        (r.end - r.first == 1).then(|| self.tree.tables.leaves[r.first as usize].kind)
    }

    /// Visits the physical tokens of this subtree in source order. Each range uses file byte coordinates.
    pub fn tokens(self) -> impl DoubleEndedIterator<Item = (Kind, Range<usize>)> + Clone + 'a {
        let record = self.record();
        (record.first..record.end).map(move |i| {
            let leaf = self.tree.tables.leaves[i as usize];
            (leaf.kind, leaf.start as usize..self.tree.offset(i + 1))
        })
    }

    /// Returns each immediate child in source order, including original tokens in gaps between child nodes.
    #[inline]
    pub fn children(self) -> Children<'a> {
        let record = self.record();
        Children {
            tree: self.tree,
            node: self.id + 1,
            node_end: record.edge,
            token: record.first,
            token_end: record.end,
        }
    }

    /// Visits only immediate child nodes. Each step skips the child's subtree and all intervening tokens.
    pub fn child_nodes(self) -> impl Iterator<Item = Self> {
        let end = self.record().edge;
        let mut next = self.id + 1;
        core::iter::from_fn(move || {
            if next >= end {
                return None;
            }
            let child = Self {
                tree: self.tree,
                id: next,
            };
            next = child.record().edge;
            Some(child)
        })
    }

    /// Visits this node and its descendants in source order without recursion.
    pub fn descendants(self) -> impl Iterator<Item = Self> {
        (self.id..self.record().edge).map(move |id| Self { tree: self.tree, id })
    }

    /// Visits this node and its descendants in source order. Omits each selected node and its entire subtree.
    pub fn descendants_pruned(self, mut skip: impl FnMut(NodeKind) -> bool) -> impl Iterator<Item = Self> {
        let end = self.record().edge;
        let mut next = self.id;
        core::iter::from_fn(move || {
            while next < end {
                let node = Self {
                    tree: self.tree,
                    id: next,
                };
                let record = node.record();
                if skip(record.kind) {
                    next = record.edge;
                } else {
                    next += 1;
                    return Some(node);
                }
            }
            None
        })
    }

    /// Visits expression operators and their physical ranges without copying the tree.
    pub fn operators(self) -> impl Iterator<Item = SyntaxOperator<'a>> {
        self.descendants().filter_map(SyntaxOperator::cast)
    }

    /// Visits literal expressions and their physical ranges.
    pub fn literals(self) -> impl Iterator<Item = LiteralExpr<'a>> {
        self.descendants().filter_map(LiteralExpr::cast)
    }

    /// Visits if and while conditions and their physical ranges.
    pub fn conditions(self) -> impl Iterator<Item = Condition<'a>> {
        self.descendants().filter_map(Condition::cast)
    }
}

/// The argument, field value or match arm at `at`, up to its comma or the next arm.
///
/// The tree keeps these parts as direct siblings and has no node for them. Use the `children` of one node for all of its
/// parts in source order. `operand` also ends a part at a binary operator. `visit` sees the range of each child once.
///
/// # Errors
/// Returns the first error of `visit`.
pub fn list_member<E>(
    children: &mut core::iter::Peekable<Children<'_>>,
    at: usize,
    operand: bool,
    mut visit: impl FnMut(&Range<usize>) -> Result<(), E>,
) -> Result<Range<usize>, E> {
    let mut pattern = false;
    let mut end = at;
    while let Some(child) = children.peek() {
        let range = match child {
            Element::Node(n) => n.range(),
            Element::Token(_, r) => r.clone(),
        };
        visit(&range)?;
        if range.start >= at {
            match child {
                Element::Token(Kind::Punct(b',' | b')' | b']' | b'}'), _) => break,
                Element::Node(n) if operand && n.kind() == NodeKind::Operator => break,
                // A block arm can omit its comma.
                Element::Node(n) if pattern && matches!(n.kind(), NodeKind::Pattern | NodeKind::Attribute) => break,
                Element::Node(n) if n.kind() == NodeKind::Pattern => pattern = true,
                _ => {}
            }
            end = range.end;
        }
        children.next();
    }
    Ok(at..end)
}

macro_rules! view {
    ($name:ident, $kind:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug)]
        pub struct $name<'a>(SyntaxNode<'a>);
        impl<'a> $name<'a> {
            /// Borrows a node of this grammatical kind.
            pub fn cast(node: SyntaxNode<'a>) -> Option<Self> {
                (node.kind() == NodeKind::$kind).then_some(Self(node))
            }
            /// Returns the underlying syntax node.
            pub fn syntax(self) -> SyntaxNode<'a> {
                self.0
            }
            /// Returns the physical byte range.
            pub fn range(self) -> Range<usize> {
                self.0.range()
            }
            /// Borrows the original spelling.
            pub fn text(self) -> &'a [u8] {
                self.0.text()
            }
        }
    };
}

view!(
    SyntaxOperator,
    Operator,
    "An expression operator in the original source."
);
view!(LiteralExpr, Literal, "A literal expression in the original source.");
view!(
    Condition,
    Condition,
    "An if condition, while condition, or match guard in the original source."
);

/// A directly owned token or child node.
#[derive(Clone, Debug)]
pub enum Element<'a> {
    /// A nested syntax node.
    Node(SyntaxNode<'a>),
    /// A lexical leaf with its physical span.
    Token(Kind, Range<usize>),
}

/// Immediate children of one syntax node.
#[derive(Clone, Debug)]
pub struct Children<'a> {
    tree: &'a SyntaxTree<'a>,
    node: u32,
    node_end: u32,
    token: u32,
    token_end: u32,
}

impl<'a> Iterator for Children<'a> {
    type Item = Element<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.node < self.node_end {
            let node = SyntaxNode {
                tree: self.tree,
                id: self.node,
            };
            let record = node.record();
            if self.token == record.first {
                self.token = record.end;
                self.node = record.edge;
                return Some(Element::Node(node));
            }
        }
        if self.token == self.token_end {
            return None;
        }
        let index = self.token;
        self.token += 1;
        let leaf = self.tree.tables.leaves[index as usize];
        Some(Element::Token(
            leaf.kind,
            leaf.start as usize..self.tree.offset(self.token),
        ))
    }
}

/// Parses a complete file. Malformed source retains its bytes, error nodes, and diagnostics.
pub fn parse(source: &[u8], edition: Edition) -> SyntaxTree<'_> {
    crate::parser::file(source, edition, crate::parser::Grammar::Items, None, None)
}

/// Parse one complete expression file, such as the input of `include!` in a constant initializer.
/// The file root retains the original bytes. Additional nontrivia tokens cause a diagnostic.
pub fn parse_expression(source: &[u8], edition: Edition) -> SyntaxTree<'_> {
    crate::parser::file(source, edition, crate::parser::Grammar::Expression, None, None)
}
