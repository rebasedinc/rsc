//! Single-file layout over the physical tokens and grammatical roles of the shared tree.

use alloc::{borrow::Cow, vec::Vec};
use core::ops::Range;
use rsc_syntax::{Children, Doc, Edition, Element, Kind, Literal, NodeKind, SyntaxNode, SyntaxTree};

use crate::Options;
use crate::attributes::{Directives, Skip, Target, skip};
use crate::chains;
use crate::imports::{Import, ImportKind};
use crate::output::Output;
use crate::{binary, macro_args, macro_input, observable, rows, type_width};

type LayoutResult<T> = Result<T, Range<usize>>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Body {
    Block,
    Module,
    Fields,
    Enum,
    EmptyFields,
    Match,
    MatchArm,
    ArmComments,
    // An arm body without the braces of its source.
    ArmTail,
    ArmPattern,
    MacroDefinition,
    AttributedExpression,
    Record,
    Function,
    FunctionBlock,
    FunctionPointer,
    InlineTail { width: u8, suffix: u8, chained: bool },
    ClosureTail { width: u8, header: bool },
    LetElse(u8),
    LiteralItem,
    TypeAlias,
    TraitAlias,
    Trait,
    ReturnType,
    ReturnGroup,
    TypePath,
    TypeArguments(bool),
    Binder,
    TypeParameters(GenericOwner),
    TupleFields,
    TupleField,
    CommentedVisibility,
    Impl,
    SingleWhere(u8),
    TypeTuple,
    Group(bool),
    Tuple,
    Array,
    PackedArray,
    IfValue,
    IfBranch,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GenericOwner {
    Function { brace: bool },
    TraitAlias,
    Impl2021,
    Item,
}

/// The place of an arm body.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Beside,
    /// In a block with rows of its own.
    Below,
    /// The two layouts do not decide. The arm keeps the form of its source.
    Unsure,
    /// Rustfmt has no layout in either place and returns the statement unchanged.
    Failed,
}

enum InsertedBlock {
    Closure,
    Arm { semicolon: bool },
}

enum Role<'s> {
    Word,
    TupleIndex,
    Punct(u8),
    GroupEdge,
    GroupComment(bool),
    RootColon,
    TypeEquals {
        width: u8,
        after_where: bool,
    },
    ValueAfter(SyntaxNode<'s>, bool),
    LetElse {
        attributed: bool,
    },
    Alternative {
        arm: bool,
        remaining: Option<(usize, bool)>,
        next: Option<usize>,
        end: usize,
    },
    Guard(SyntaxNode<'s>),
    ArmArrow(Option<SyntaxNode<'s>>),
    ArmComments {
        line: bool,
    },
    ShortIf {
        width: u8,
        end: usize,
    },
    OpenPipe(SyntaxNode<'s>),
    ClosureComma(usize),
    ClosePipe(SyntaxNode<'s>, bool),
    /// The empty parentheses of a call, or of a function signature when the flag is set, with their owner.
    EmptyCall(SyntaxNode<'s>, bool),
    ListOpen(ListKind, bool),
    CallOpen(ListKind, bool, SyntaxNode<'s>, CallFit),
    ElementComma(Children<'s>),
    CallClose,
    TupleClose,
    RecordValue(SyntaxNode<'s>),
    DeclaredType {
        ty: SyntaxNode<'s>,
        item: bool,
    },
    RecordComma,
    RecordClose,
    RecordRest,
    ParametersComma,
    ParametersClose,
    ArrayValues(SyntaxNode<'s>),
    ArrayClose,
    RepeatSeparator(bool),
    WhereStart(Option<(u8, usize)>),
    WhereColon(Option<type_width::WhereBounds>),
    WhereBound,
    WhereComma,
    WhereEnd,
    EmptyWhere(bool),
    ListComma(bool),
    ArmComma {
        after_block: bool,
    },
    Prefix,
    Infix,
    Binary(SyntaxNode<'s>),
    ReturnBound,
    AssociatedBound(SyntaxNode<'s>),
    TraitColon {
        width: u8,
        end: usize,
    },
    TraitBound,
    Postfix(SyntaxNode<'s>),
    Range,
    Generic,
    BinderClose,
    Brace(Body),
    Attribute {
        node: Option<SyntaxNode<'s>>,
        // No macro reads the list of this derive.
        free: bool,
        inline: bool,
        parameter: Option<(u8, u8)>,
        // The width of a tuple field after its attribute.
        field: Option<u8>,
        parent: NodeKind,
        comma: bool,
    },
    VisibilityEnd,
    ImplFor(u8),
    TypeOpen,
    IndexOpen(SyntaxNode<'s>),
    Macro(SyntaxNode<'s>, bool, macro_args::Layout),
    MacroRules(SyntaxNode<'s>),
    ProtectedItem,
    SkippedItem(SyntaxNode<'s>),
    OriginalExpression,
    OriginalSignature,
    Import(SyntaxNode<'s>, ImportKind),
    Comment(Kind),
}

struct Part<'s> {
    text: &'s [u8],
    range: Range<usize>,
    role: Role<'s>,
}

impl Part<'_> {
    fn shares_line(&self, next: &Self, source: &[u8]) -> bool {
        !source[self.range.end..next.range.start].contains(&b'\n')
    }

    /// A plain comment that ends the row of its item. Rustfmt aligns a run of such comments, line or block.
    fn ends_row(&self, source: &[u8]) -> bool {
        match self.role {
            Role::Comment(Kind::LineComment(Doc::None)) => true,
            Role::Comment(Kind::BlockComment(Doc::None)) => {
                !self.text.contains(&b'\n')
                    && source[self.range.start + self.text.len()..]
                        .iter()
                        .find(|b| !matches!(b, b' ' | b'\t' | b'\r'))
                        .is_none_or(|&b| b == b'\n')
            }
            _ => false,
        }
    }

    fn has_trailing_comment(&self, next: Option<&Self>, source: &[u8]) -> bool {
        next.is_some_and(|p| matches!(p.role, Role::Comment(_)) && self.shares_line(p, source))
    }

    fn ends_item(&self, next: Option<&Self>, source: &[u8]) -> bool {
        !next.is_some_and(|p| p.text == b";") && !self.has_trailing_comment(next, source)
    }

    fn binding_prefix(&self) -> bool {
        matches!(self.text, b"ref" | b"mut" | b"@")
    }

    fn leads_empty_arm(&self) -> bool {
        matches!(self.role, Role::ArmArrow(Some(tail)) if tail.kind() == NodeKind::Block
            && tail.text().strip_prefix(b"{").is_some_and(|rest| rest.trim_ascii_start() == b"}"))
    }

    fn closes_arm(&self) -> bool {
        self.text == b"}" && matches!(self.role, Role::Brace(Body::MatchArm))
    }

    fn keeps_blank_before(&self, next: &Self, style: crate::StyleEdition, owner: Option<&Frame<'_>>) -> bool {
        if matches!(next.role, Role::Brace(_)) && next.text == b"}" || matches!(next.role, Role::GroupEdge) {
            return false;
        }
        match self.role {
            Role::Brace(body) if self.text == b"{" => {
                body == Body::Module
                    || matches!(next.role, Role::Comment(_))
                        && owner.is_none_or(|f| f.node.kind() != NodeKind::Block || block_comments(f.node).is_some())
            }
            Role::GroupEdge
            | Role::GroupComment(true)
            | Role::ListOpen(ListKind::Record, _)
            | Role::WhereStart(_)
            | Role::WhereEnd => false,
            Role::Attribute {
                parent: NodeKind::Field,
                ..
            }
            | Role::ElementComma(_)
                if matches!(next.role, Role::Comment(_)) =>
            {
                false
            }
            Role::WhereComma => style == crate::StyleEdition::E2021 || matches!(next.role, Role::Comment(_)),
            _ => true,
        }
    }
}

struct Frame<'s> {
    node: SyntaxNode<'s>,
    children: Children<'s>,
    body: Body,
    arm_pattern: bool,
    after_path: bool,
    after_item: bool,
    saw_pipe: bool,
    saw_comma: bool,
    after_arm_block: bool,
    inspected_attributes: bool,
    wrapped: bool,
}

/// An empty argument list can separate a cast type from a comparison or shift.
fn removable_angles(node: SyntaxNode<'_>, body: Body, source: &[u8], edition: Edition) -> bool {
    if !type_width::empty_angles(node) {
        return false;
    }
    if body != Body::TypePath {
        return true;
    }
    let rest = &source[node.range().end..];
    let next = rsc_syntax::lex(rest, edition)
        .find(|t| !matches!(t.kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)));
    !next.is_some_and(|t| t.kind == Kind::Punct(b'<') && rest.get(t.range.end) != Some(&b'='))
}

impl<'s> Frame<'s> {
    fn new(lim: crate::Limits, node: SyntaxNode<'s>, body: Body, wrapped: bool) -> Self {
        Self {
            node,
            children: node.children(),
            body: if body == Body::Enum && !type_width::compact_variants(lim, node) {
                Body::Fields
            } else {
                body
            },
            arm_pattern: body == Body::ArmPattern,
            after_path: false,
            after_item: false,
            saw_pipe: false,
            saw_comma: false,
            after_arm_block: false,
            inspected_attributes: false,
            wrapped,
        }
    }

    /// Return the closing brace of a fieldless body. Only block comments can stay inside a single line.
    fn field_end(&self, inline: bool) -> Option<usize> {
        for child in self.children.clone() {
            match child {
                Element::Token(Kind::Whitespace | Kind::BlockComment(Doc::None), _) => {}
                Element::Token(Kind::LineComment(Doc::None), _) if !inline => {}
                Element::Token(Kind::Punct(b'}'), r) => return Some(r.start),
                _ => return None,
            }
        }
        None
    }

    /// A record owns the field name and colon. Nested calls own their internal commas.
    /// Leave trailing comments and the separator for the list.
    fn skipped_element(&mut self, end: &mut usize) {
        let mut rest = self.children.clone();
        while let Some(child) = rest.next() {
            *end = match child {
                Element::Token(Kind::Punct(b',' | b';' | b'}' | b')' | b']'), _) => break,
                Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => continue,
                Element::Token(_, span) => span.end,
                Element::Node(value) => value.range().end,
            };
            self.children = rest.clone();
        }
    }

    /// If a plain return path cannot fit on its own row, keep the source signature up to the body.
    fn long_signature(&mut self, lim: crate::Limits, indent: usize) -> Option<usize> {
        let mut children = self.children.clone();
        let result = children.find_map(|child| match child {
            Element::Node(n) if n.kind() == NodeKind::Type => Some(n),
            _ => None,
        })?;
        if !type_width::type_overflows(lim, result, indent, 3) {
            return None;
        }
        let block = children
            .clone()
            .find(|c| !matches!(c, Element::Token(Kind::Whitespace, _)))?;
        if let Element::Node(n) = block
            && n.kind() == NodeKind::Block
        {
            self.children = children;
            return Some(n.range().start);
        }
        None
    }

    /// Consume the script header only when the parser found a complete frontmatter fence.
    fn script_header(&mut self) -> Option<Range<usize>> {
        let mut children = self.children.clone();
        let mut start = 0;
        while let Some(Element::Token(kind, range)) = children.next() {
            match kind {
                Kind::Bom => start = range.end,
                Kind::Whitespace | Kind::Shebang => {}
                Kind::Frontmatter => {
                    self.children = children;
                    return Some(start..range.end);
                }
                _ => break,
            }
        }
        None
    }

    fn following_node(&mut self, next: &mut Option<Element<'s>>) -> Option<SyntaxNode<'s>> {
        *next = self
            .children
            .find(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
        match next.as_ref()? {
            Element::Node(n) => Some(*n),
            Element::Token(_, _) => None,
        }
    }
}

/// Keep shallow layout state on the stack. Allocate only for entries beyond the inline slots.
pub(super) struct Stack<T, const N: usize> {
    inline: [Option<T>; N],
    extra: Vec<T>,
    depth: usize,
}

impl<T, const N: usize> Default for Stack<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const N: usize> Stack<T, N> {
    fn new() -> Self {
        Self {
            inline: [const { None }; N],
            extra: Vec::new(),
            depth: 0,
        }
    }

    fn is_empty(&self) -> bool {
        self.depth == 0
    }

    fn iter(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.range(0..self.depth)
    }

    fn range(&self, range: Range<usize>) -> impl DoubleEndedIterator<Item = &T> {
        self.inline[range.start.min(N)..range.end.min(N)]
            .iter()
            .flatten()
            .chain(&self.extra[range.start.saturating_sub(N)..range.end.saturating_sub(N)])
    }

    pub(super) fn truncate(&mut self, depth: usize) {
        if depth < self.depth {
            self.inline[depth.min(N)..self.depth.min(N)].fill_with(|| None);
            self.extra.truncate(depth.saturating_sub(N));
            self.depth = depth;
        }
    }

    fn last(&self) -> Option<&T> {
        match self.inline.get(self.depth.checked_sub(1)?) {
            Some(slot) => slot.as_ref(),
            None => self.extra.last(),
        }
    }

    fn last_mut(&mut self) -> Option<&mut T> {
        match self.inline.get_mut(self.depth.checked_sub(1)?) {
            Some(slot) => slot.as_mut(),
            None => self.extra.last_mut(),
        }
    }

    pub(super) fn push(&mut self, value: T) {
        if let Some(slot) = self.inline.get_mut(self.depth) {
            *slot = Some(value);
        } else {
            self.extra.push(value);
        }
        self.depth += 1;
    }

    fn pop_if(&mut self, predicate: impl FnOnce(&T) -> bool) -> Option<T> {
        if predicate(self.last()?) { self.pop() } else { None }
    }

    fn pop(&mut self) -> Option<T> {
        self.depth = self.depth.checked_sub(1)?;
        match self.inline.get_mut(self.depth) {
            Some(slot) => slot.take(),
            None => self.extra.pop(),
        }
    }
}

type Bodies = Stack<Body, 8>;
type Lists = Stack<List, 4>;
type Commas = Stack<usize, 8>;
type Headers = Stack<(usize, usize, usize), 2>;

struct Parts<'s> {
    source: &'s [u8],
    edition: Edition,
    style: crate::StyleEdition,
    observed: Option<SyntaxNode<'s>>,
    rebound: observable::Rebound,
    input: Input,
    statement: Option<(SyntaxNode<'s>, Body)>,
    control_brace: Option<usize>,
    impl_type: Option<u8>,
    next_hash: usize,
    chain: Option<SyntaxNode<'s>>,
    // A chain whose attributes print before its receiver.
    attributed_chain: Option<SyntaxNode<'s>>,
    chain_comments: Range<usize>,
    // The list and the renderer inspect the first argument in succession.
    first_argument: Option<chains::Shape<'s>>,
    binary_groups: Stack<SyntaxNode<'s>, 2>,
    directives: Directives<'s>,
    stack: Stack<Frame<'s>, 4>,
    // Only the active frame can look ahead before returning a token.
    next_child: Option<Element<'s>>,
    // Each statement or item without a layout keeps its source.
    kept: Vec<Range<usize>>,
    // A trial renders one statement with a fixed position for one assignment value.
    trial: Option<Trial>,
    // The start of the assignment value whose position a trial fixed. The chain renderer keeps that position.
    decided: Option<usize>,
}

/// Each trial inside another one multiplies the work, so this many can nest.
const TRIALS: u8 = 3;

/// A trial renders the statement that ends at `end` and puts the value at `value` beside or below its operator.
/// It records the output offset where the value starts.
struct Trial {
    // The number of trials around the values inside this one.
    level: u8,
    // The start of the statement.
    statement: usize,
    // Rustfmt has no layout for the statement with the value in this position.
    failed: bool,
    // The code rows past the limit in the statements inside this one.
    nested: usize,
    value: usize,
    moved: bool,
    end: usize,
    file: bool,
    mark: Option<usize>,
}

impl<'s> Parts<'s> {
    /// Read the frame of one node. `start` is the first byte that a token can have.
    fn new(
        frame: Frame<'s>,
        start: usize,
        edition: Edition,
        style: crate::StyleEdition,
        rebound: observable::Rebound,
        directives: Directives<'s>,
    ) -> Self {
        let source = frame.node.source();
        let mut stack = Stack::new();
        stack.push(frame);
        Self {
            source,
            edition,
            style,
            observed: None,
            rebound,
            input: Input::File,
            statement: None,
            control_brace: None,
            impl_type: None,
            next_hash: source[start..]
                .iter()
                .position(|&b| b == b'#')
                .map_or(source.len(), |at| start + at),
            chain: None,
            attributed_chain: None,
            chain_comments: 0..0,
            first_argument: None,
            binary_groups: Stack::new(),
            directives,
            stack,
            next_child: None,
            kept: Vec::new(),
            trial: None,
            decided: None,
        }
    }

    /// Render the current statement with its assignment value beside or below `=`. Return the output and the offset
    /// where the value starts. Only a statement directly in a block has a trial.
    fn assignment_trial(
        &self,
        lim: crate::Limits,
        options: Options,
        (statement, depth, file): (SyntaxNode<'s>, usize, bool),
        value: SyntaxNode<'s>,
        moved: bool,
    ) -> Option<(Vec<u8>, usize)> {
        let span = statement.range();
        let mut frames = self.stack.iter().rev().skip_while(|f| f.node.range() != span);
        let block = frames.nth(1)?;
        if block.node.kind() != NodeKind::Block {
            return None;
        }
        let mut frame = Frame::new(lim, block.node, block.body, block.wrapped);
        let next_child = frame
            .children
            .by_ref()
            .find(|e| matches!(e, Element::Node(n) if n.range() == span));
        next_child.as_ref()?;
        let directives = self.directives.clone();
        // The scope check of an attributed item runs after the real render. A trial compares only layouts.
        let mut parts = Parts {
            input: self.input,
            next_child,
            kept: self.kept.clone(),
            trial: Some(Trial {
                // A trial of an assignment starts no other trial.
                level: TRIALS + 1,
                statement: span.start,
                failed: false,
                nested: 0,
                value: value.range().start,
                moved,
                end: span.end,
                file,
                mark: None,
            }),
            ..Parts::new(frame, span.start, self.edition, self.style, self.rebound, directives)
        };
        let output = render(self.source, &mut parts, options, depth).ok()?.into_owned();
        Some((output, parts.trial?.mark?))
    }

    /// Rustfmt moves an assignment value below `=` when it takes several rows beside `=` and one row below it
    /// (`choose_rhs`, `prefer_next_line`: the lower render has no line break and fits). Render the statement both ways
    /// and apply that rule. A value that `wide` marks cannot take one row beside `=`, so it needs no upper render.
    fn moves_to_one_row(
        &self,
        lim: crate::Limits,
        options: Options,
        at: (SyntaxNode<'s>, usize, bool),
        value: SyntaxNode<'s>,
        wide: bool,
    ) -> bool {
        let several = |(output, mark): &(Vec<u8>, usize)| {
            output[*mark..].trim_ascii().contains(&b'\n') || code_row_past(lim, output, self.edition)
        };
        // The row holds the semicolon, so the value leaves that column free (`Local::rewrite`: `shape.sub_width(1)`).
        // A chain counts each try twice (`format_last_child`). A row at the limit keeps the measured position: there
        // rustfmt also applies list widths that the one-row render does not check.
        let tries = value.text().iter().rev().take_while(|&&b| b == b'?').count();
        self.assignment_trial(lim, options, at, value, true)
            .is_some_and(|below| {
                !several(&below)
                    && below.0[below.1..]
                        .split(|&b| b == b'\n')
                        .next()
                        .is_some_and(|row| chains::row_width(row) + tries < lim.max)
            })
            && (wide
                || self
                    .assignment_trial(lim, options, at, value, false)
                    .is_some_and(|beside| several(&beside)))
    }

    fn level(&self) -> u8 {
        self.trial.as_ref().map_or(0, |trial| trial.level)
    }

    /// Lay out a value as rustfmt rewrites it for one shape: beside an operator, from `column` to a terminator, or on
    /// rows of its own. Return its rows, or `None` when rustfmt has no layout there. The value starts at the source
    /// offset `at`. The statement `__ = value;` stands for the operator and its left side.
    fn value_rows(
        &self,
        options: Options,
        (text, at): (&[u8], usize),
        column: Option<usize>,
        depth: usize,
    ) -> Option<Vec<u8>> {
        // The rows of a macro group move with the source row that opens the group.
        let row = self.source[..at]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |end| end + 1);
        let indent = self.source[row..].iter().take_while(|&&b| b == b' ').count();
        let mut code = b"{\n".to_vec();
        let statement = code.len() + indent;
        code.resize(statement, b' ');
        if let Some(column) = column {
            code.resize(statement + column.checked_sub(depth * 4 + b" = ".len())?.max(1), b'_');
            code.extend_from_slice(b" = ");
        }
        let value = code.len();
        code.extend_from_slice(text);
        let close: &[u8] = if column.is_some() { b";\n}" } else { b"\n}" };
        code.extend_from_slice(close);
        let tree = rsc_syntax::parse_expression(&code, self.edition);
        if tree.diagnostics().iter().any(|d| d.rejects_parse()) {
            return None;
        }
        let frame = Frame::new(crate::Limits::new(options.width), tree.root(), Body::Block, false);
        let directives = self.directives.clone();
        let mut parts = Parts {
            trial: Some(Trial {
                level: self.level() + 1,
                statement,
                failed: false,
                nested: 0,
                value,
                moved: column.is_none(),
                end: usize::MAX,
                file: true,
                mark: None,
            }),
            ..Parts::new(frame, 0, self.edition, self.style, self.rebound, directives)
        };
        let output = render(&code, &mut parts, options, depth - 1).ok()?;
        let trial = parts.trial.filter(|trial| !trial.failed)?;
        let rows = output.trim_ascii_end().strip_suffix(b"}")?.trim_ascii_end();
        let rows = if column.is_some() {
            rows.strip_suffix(b";")?.get(trial.mark?..)?
        } else {
            rows.trim_ascii_start().strip_prefix(b"{")?
        };
        Some(rows.trim_ascii().to_vec())
    }

    /// Choose the side of an arm body as rustfmt does (`rewrite_match_body`): render it beside the arrow and in a
    /// block, then compare the rows. The row of the arm takes `used` columns up to its arrow. `separate` excludes that
    /// row, and `braced` tells that the source has a block.
    fn arm_side(
        &self,
        options: Options,
        body: SyntaxNode<'_>,
        (used, depth): (usize, usize),
        separate: bool,
        braced: bool,
    ) -> Side {
        // A condition or a loop header always starts its own row.
        if chains::is_if(body) || matches!(chains::multiline_loop(body), Some(b"for" | b"while")) {
            return Side::Below;
        }
        if self.level() >= TRIALS {
            return Side::Unsure;
        }
        let lim = crate::Limits::new(options.width);
        // The arm reserves its comma. A jump also reserves its semicolon.
        let jump = is_jump(body, self.source);
        let column = used + 1 + usize::from(jump);
        let fits = |text: &[u8]| {
            // The first row also holds the tries of a call that opens there.
            let link = |row: &[u8]| {
                let text = row.trim_ascii_start();
                text.starts_with(b".") && row.len() - text.len() <= (depth + 1) * 4
            };
            let mut others = text.split(|&b| b == b'\n').skip(1).peekable();
            let tries = if others.peek().is_none() || others.any(link) {
                0
            } else {
                chains::tries_width(body)
            };
            rows::first_fits(lim, column + tries, text, self.edition)
        };
        let at = body.range().start;
        let header = chains::match_header(body);
        let mut text = Cow::Borrowed(header.as_deref().unwrap_or_else(|| body.text()));
        let beside = if separate {
            None
        } else {
            self.value_rows(options, (&text, at), Some(column), depth)
        };
        if beside.as_ref().is_some_and(|rows| !rows.contains(&b'\n') && fits(rows)) {
            return Side::Beside;
        }
        // The arms of a match move with its header. A block in the source stays around a header of several rows. Without
        // one, the brace of a subject that ends at the limit takes a row of its own.
        if header.is_some() {
            let whole = |text: &[u8]| match rows::second(text) {
                Some(b"_ => {}") => true,
                Some(b"{") => !braced,
                _ => false,
            };
            return if beside.is_some_and(|rows| fits(&rows) && whole(&rows))
                || !braced
                    && !self
                        .value_rows(options, (&text, at), None, depth + 1)
                        .is_some_and(|rows| whole(&rows))
            {
                Side::Beside
            } else {
                Side::Below
            };
        }
        // Style 2021 prints no semicolon after a jump. Style 2024 accepts a string past the limit.
        let style_2024 = self.style == crate::StyleEdition::E2024;
        if jump && style_2024 {
            text.to_mut().push(b';');
        }
        let string = style_2024 && matches!(body.single_token(), Some(Kind::Literal(_)));
        let below = self
            .value_rows(options, (&text, at), None, depth + 1)
            .filter(|rows| string || (depth + 1) * 4 + chains::row_width(rows::first(rows)) <= lim.max);
        let (beside, below) = match (beside, below) {
            // A callee that fits only below the arrow goes there, because that layout has the shorter rows.
            (None, None)
                if chains::binding_call_head(lim, body, lim.max.saturating_sub(column))
                    .is_some_and(|head| column + head > lim.max && (depth + 1) * 4 + head <= lim.max) =>
            {
                return Side::Below;
            }
            (None, None) => return Side::Failed,
            (Some(_), Some(below)) if !below.contains(&b'\n') => return Side::Below,
            _ if chains::combines(body) => return Side::Unsure,
            (None, Some(_)) => return Side::Below,
            // Rustfmt does not break a range inside an index here.
            (Some(beside), _) if rows::second(&beside).is_some_and(|row| row.starts_with(b"..")) => {
                return Side::Unsure;
            }
            // A first row past the limit is no better place. The arm keeps the form of its source.
            (Some(beside), None) => return if fits(&beside) { Side::Beside } else { Side::Unsure },
            (Some(beside), Some(below)) => (beside, below),
        };
        if !chains::extends_arm(body) {
            return Side::Below;
        }
        let row = rows::first(&beside);
        if !fits(&beside) {
            // Rustfmt can break a chain at each link instead.
            let links = chains::is_chain(body) || !rows::opens(row) && !row.ends_with(b"<");
            return if links && row.contains(&b'.') {
                Side::Unsure
            } else {
                Side::Below
            };
        }
        if rows::prefer_below(lim, column, &beside, &below)
            || rows::breaks_last_call(lim, column, &beside) && !rows::breaks_last_call(lim, (depth + 1) * 4, &below)
        {
            Side::Below
        } else {
            Side::Beside
        }
    }

    /// An argument list can belong to a trait directly or to the result of a callable trait.
    /// Look through only that result. A nested type argument has its own indentation.
    fn continued_bound(&self) -> Option<(SyntaxNode<'s>, SyntaxNode<'s>)> {
        let mut frames = self.stack.iter().rev();
        let mut path = frames.next()?;
        if path.node.kind() == NodeKind::Generics {
            path = frames.next()?;
        }
        if path.node.kind() != NodeKind::Path {
            return None;
        }
        let mut owner = frames.next()?;
        if owner.node.kind() == NodeKind::Type
            && let Some(callable) = frames.next()
            && callable.node.kind() == NodeKind::Path
            && self.source[callable.node.range().start..owner.node.range().start]
                .trim_ascii_end()
                .ends_with(b"->")
        {
            path = callable;
            owner = frames.next()?;
        }
        if !matches!(owner.node.kind(), NodeKind::Type | NodeKind::Where)
            || matches!(owner.body, Body::ReturnType | Body::ReturnGroup)
            || !opaque_parameter(owner.node, self.source)
                && !self.source[path.node.range().end..owner.node.range().end]
                    .trim_ascii_start()
                    .starts_with(b"+")
        {
            return None;
        }
        Some((owner.node, path.node))
    }

    /// Keep the spacing between comments in an empty input list. Leave its closing parenthesis for the list.
    fn input_comments(&mut self, first: &Part<'s>) -> Option<(&'s [u8], bool)> {
        let Role::Comment(kind @ (Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None))) = first.role else {
            return None;
        };
        let frame = self.stack.last_mut()?;
        if !matches!(frame.body, Body::Function | Body::FunctionPointer) && frame.node.kind() != NodeKind::Path {
            return None;
        }
        let mut children = frame.children.clone();
        let mut line = matches!(kind, Kind::LineComment(_));
        let mut end = first.range.end;
        loop {
            let before = children.clone();
            match children.next()? {
                Element::Token(Kind::Whitespace, _) => {}
                Element::Token(k @ (Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)), range) => {
                    line = matches!(k, Kind::LineComment(_));
                    end = range.end;
                }
                Element::Token(Kind::Punct(b')'), _) => {
                    frame.children = before;
                    return Some((&self.source[first.range.start..end], line));
                }
                _ => return None,
            }
        }
    }

    /// A dot keeps the preceding question marks on the receiver. Only operators outside comments count.
    fn chain_tries(&mut self, start: usize) -> usize {
        if start < self.chain_comments.end {
            return 0;
        }
        let mut tries = 0;
        for frame in self
            .stack
            .iter()
            .rev()
            .take_while(|f| f.node.kind() == NodeKind::Postfix)
        {
            for child in frame.children.clone() {
                match child {
                    Element::Token(
                        Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None),
                        r,
                    ) => {
                        // Remember rejected runs too. Each comment needs only one lookahead.
                        self.chain_comments = r.end..r.end;
                    }
                    // An attribute can observe punctuation spacing. Leave its question marks in place.
                    Element::Node(op)
                        if self.observed.is_none() && op.kind() == NodeKind::Operator && op.text() == b"?" =>
                    {
                        tries += 1
                    }
                    Element::Node(op) if op.kind() == NodeKind::Operator && op.text() == b"." => {
                        self.chain_comments = start..op.range().start;
                        return tries;
                    }
                    _ => return 0,
                }
            }
        }
        0
    }

    fn group_comments(
        &mut self,
        lim: crate::Limits,
        part: &mut Part<'s>,
        next: &mut Option<Part<'s>>,
        join_blocks: bool,
        comments_only: bool,
        call_end: bool,
    ) -> LayoutResult<()> {
        if matches!(part.role, Role::Comment(Kind::LineComment(Doc::None))) || call_end {
            while let Some(comment) = next.as_ref().filter(|n| {
                matches!(n.role, Role::Comment(Kind::LineComment(Doc::None)))
                    || matches!(n.role, Role::Comment(Kind::BlockComment(Doc::None)))
                        && (call_end || comments_only && !n.text.contains(&b'\n'))
            }) {
                let gap = &self.source[part.range.end..comment.range.start];
                if !gap.iter().all(u8::is_ascii_whitespace) || blank_line(gap) || call_end && !gap.contains(&b'\n') {
                    break;
                }
                part.range.end = comment.range.end;
                *next = self.read(lim)?;
            }
        } else if join_blocks && matches!(part.role, Role::Comment(Kind::BlockComment(Doc::None))) {
            while let Some(comment) = next.as_ref().filter(|p| {
                matches!(p.role, Role::Comment(Kind::BlockComment(Doc::None))) && part.shares_line(p, self.source)
            }) {
                part.range.end = comment.range.end;
                part.text = &self.source[part.range.clone()];
                *next = self.read(lim)?;
            }
        }
        Ok(())
    }

    /// Check a name against the line it would occupy after the list or binding breaks.
    fn wide_name(&self, part: &Part<'_>, lines: &Lines<'_>, lists: &Lists, statement: SyntaxNode<'_>) -> bool {
        let lim = lines.lim;
        let mut frames = self.stack.iter().rev();
        let Some(mut frame) = frames.next() else { return false };
        let name = part.text.strip_prefix(b"r#").unwrap_or(part.text);
        if !matches!(name.first(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
            || !name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            return false;
        }
        // A name in a vertical type list must fit with its comma.
        if lines.depth * 4 + part.text.len() + 1 > lim.max
            && lists
                .last()
                .is_some_and(|list| list.vertical() && matches!(list.kind, ListKind::Types(g) if g.close == b'>'))
        {
            return true;
        }
        // A qualified call has no break between its final path segments and the opening parenthesis.
        if lists.is_empty()
            && lines.column() + part.text.len() >= lim.max
            && !self.source[part.range.end..].trim_ascii_start().starts_with(b"::<")
            && lines.bytes[lines.start..].ends_with(b"::")
            && self.source[part.range.end..]
                .trim_ascii_start()
                .first()
                .is_some_and(|b| matches!(b, b'(' | b':'))
        {
            return true;
        }
        if statement.kind() == NodeKind::Item && self.stack.iter().any(|f| f.node.kind() == NodeKind::Where) {
            // Each nested argument must fit its own line with a comma before the list can use one line.
            let pending = lists
                .iter()
                .filter(|list| !list.vertical() && matches!(list.kind, ListKind::Types(_)))
                .count();
            return (lines.depth + pending) * 4 + part.text.len() + 1 > lim.max;
        }
        if statement.kind() == NodeKind::Item && self.stack.iter().any(|f| f.node.kind() == NodeKind::Field) {
            // A field type can use a continuation. A function pointer fits its inputs without reserving a comma.
            let nested = lists.last().is_some_and(|list| list.vertical());
            let comma = !nested || !self.stack.iter().any(|f| f.body == Body::FunctionPointer);
            return (lines.depth + usize::from(!nested)) * 4 + part.text.len() + usize::from(comma) > lim.max;
        }
        // Prefixes and grouping parentheses cannot split from the operand. A tuple has its own comma.
        let mut wrapped = None;
        while frame.node.kind() == NodeKind::Prefix || frame.body == Body::Group(false) {
            wrapped = Some(frame.node);
            let Some(parent) = frames.next() else { return false };
            frame = parent;
        }
        let owner = frame.node;
        let (start, end, width) = if let Some(value) = wrapped {
            let Some(width) = chains::operand_width(lim, value) else {
                return false;
            };
            // The printer can omit redundant pairs. The parent still owns the full source range.
            let span = if value.kind() == NodeKind::Aggregate {
                owner
                    .children()
                    .find_map(|child| match child {
                        Element::Node(n) if n.range().contains(&value.range().start) => Some(n.range()),
                        _ => None,
                    })
                    .unwrap_or_else(|| value.range())
            } else {
                value.range()
            };
            (span.start, span.end, width)
        } else {
            (part.range.start, part.range.end, part.text.len())
        };
        let (indent, separator) = match owner.kind() {
            // A standalone list cannot move below a binding. Each singleton needs a row for its element.
            NodeKind::Aggregate
                if lists.depth > 1
                    && lines.column() == lines.depth * 4 + lists.depth
                    && lists.iter().all(|list| !list.vertical() && list.kind.singleton())
                    && lines.depth * 4 + width + 2 * lists.depth + usize::from(statement.text().ends_with(b";"))
                        <= lim.max =>
            {
                (lists.depth, 1)
            }
            // A method inside a callback already has its continuation indentation.
            NodeKind::Postfix
                if owner.range().start < start
                    && lines.bytes.ends_with(b".")
                    && self.source[part.range.end..].trim_ascii_start().starts_with(b"()") =>
            {
                return false;
            }
            NodeKind::Postfix | NodeKind::Aggregate if owner.range().start < start => {
                (usize::from(lists.last().is_some_and(|list| !list.vertical())), 1)
            }
            NodeKind::Expression if owner.text().starts_with(b"return") && owner.range().end == end => {
                let semicolon = self.source[end..].trim_ascii_start().starts_with(b";");
                (0, b"return ".len() + 1 + usize::from(semicolon))
            }
            NodeKind::Statement if matches!(self.source[end..owner.range().end].trim_ascii(), b"" | b";") => (
                usize::from(owner.range().start < start && lines.column() + part.text.len() > lines.depth * 4 + width),
                usize::from(owner.text().ends_with(b";")),
            ),
            NodeKind::Let if owner.range().end == end => (usize::from(!lines.at_start()), 0),
            NodeKind::Binary
                if owner.range().start == start || binary::operator(owner).is_some_and(binary::assignment) =>
            {
                (
                    usize::from(lines.column() + part.text.len() > lines.depth * 4 + width),
                    0,
                )
            }
            NodeKind::Binary if wrapped.is_some() && owner.range().end == end => {
                let Some(op) = binary::operator(owner).filter(|op| binary::breakable(op)) else {
                    return false;
                };
                let semicolon = self.source[end..].trim_ascii_start().starts_with(b";");
                (0, op.len() + 1 + usize::from(semicolon))
            }
            _ => return false,
        };
        (lines.depth + indent) * 4 + width + separator > lim.max
    }

    /// Each visit consumes a child or closes its owner. The stack holds only active ancestors.
    fn read(&mut self, lim: crate::Limits) -> LayoutResult<Option<Part<'s>>> {
        self.chain = None;
        self.statement = None;
        self.control_brace = None;
        self.impl_type = None;
        while let Some(frame) = self.stack.last_mut() {
            let parent = frame.node.kind();
            let child = self.next_child.take().or_else(|| frame.children.next());
            if let Some(trial) = &self.trial
                && match &child {
                    Some(Element::Node(n)) => n.range().start >= trial.end,
                    Some(Element::Token(_, r)) => r.start >= trial.end,
                    None => false,
                }
            {
                return Ok(None);
            }
            match child {
                Some(Element::Node(_)) if frame.body == Body::PackedArray => {
                    let array = frame.node;
                    let Some(close @ Element::Token(Kind::Punct(b']'), _)) = frame.children.by_ref().last() else {
                        return Err(array.range());
                    };
                    self.next_child = Some(close);
                    let range = array.range().start + 1..array.range().end - 1;
                    return Ok(Some(Part {
                        text: &self.source[range.clone()],
                        range,
                        role: Role::ArrayValues(array),
                    }));
                }
                Some(Element::Node(mut node)) => {
                    if node.kind() == NodeKind::Aggregate
                        && self.observed.is_none_or(|s| s.range().end <= node.range().start)
                    {
                        while let Some(inner) = nested_group(node) {
                            node = inner;
                        }
                    }
                    let closure_block = node.kind() == NodeKind::Block
                        && parent == NodeKind::Expression
                        && frame.saw_pipe
                        && frame.body != Body::AttributedExpression
                        && self.observed.is_none_or(|n| node.range().start >= n.range().end)
                        && !frame.node.child_nodes().any(|n| n.kind() == NodeKind::Type);
                    if closure_block {
                        node = chains::closure_block(node);
                    }
                    // Rustfmt retains one empty statement after a local item, except after a use declaration.
                    let after_item = frame.after_item;
                    frame.after_item = parent == NodeKind::Block
                        && node.kind() == NodeKind::Item
                        && item_head(node, self.source) != b"use";
                    frame.after_path = parent == NodeKind::Pattern && node.kind() == NodeKind::Path;
                    let mut range = node.range();
                    if frame.body == Body::Match {
                        frame.after_arm_block = node.kind() == NodeKind::Block;
                    }
                    if self.next_hash < range.start {
                        self.next_hash = self.source[range.start..]
                            .iter()
                            .position(|&b| b == b'#')
                            .map_or(self.source.len(), |at| range.start + at);
                    }
                    if self.next_hash < range.end
                        && self.observed.is_none_or(|outer| outer.range().end <= range.start)
                        && observable::fragment(node, self.rebound)
                    {
                        self.observed = Some(node);
                    }
                    if node.kind() == NodeKind::Postfix
                        && (parent != NodeKind::Postfix || node.range().start != frame.node.range().start)
                    {
                        self.chain = Some(node);
                    }
                    if parent == NodeKind::Block && matches!(node.kind(), NodeKind::Postfix | NodeKind::Aggregate) {
                        self.statement = Some((node, Body::Block));
                    }
                    let mut body = Body::Block;
                    let role = match node.kind() {
                        NodeKind::Statement if self.kept.contains(&range) => Some(Role::ProtectedItem),
                        NodeKind::Item if self.kept.contains(&range) => Some(Role::SkippedItem(node)),
                        NodeKind::Statement if node.text() == b";" && !after_item => continue,
                        NodeKind::Generics if matches!(parent, NodeKind::Item | NodeKind::Path)
                            && removable_angles(node, frame.body, self.source, self.edition)
                            && !self.observed.is_some_and(|n| n.range().contains(&range.start)) => {
                            let before = frame.node.children()
                                .take_while(|c| !matches!(c, Element::Node(n) if n.range().start == range.start))
                                .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _))).last();
                            if matches!(before, Some(Element::Token(Kind::Ident | Kind::RawIdent, _)))
                                || matches!(before, Some(Element::Token(Kind::Keyword, r)) if &self.source[r.start..r.end] == b"impl") {
                                continue;
                            }
                            None
                        }
                        NodeKind::Where if node.text() == b"where" => {
                            let explicit = frame.body == Body::Function && frame.node.child_nodes().any(|n| n.kind() == NodeKind::Type);
                            if !explicit && !self.observed.is_some_and(|n| n.range().contains(&range.start))
                                && !frame.node.children().any(|c| matches!(c, Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _)))
                            {
                                continue;
                            }
                            Some(Role::EmptyWhere(explicit))
                        }
                        NodeKind::Statement | NodeKind::Field | NodeKind::Parameter
                            if self.next_hash < range.end && node.children().any(|c| matches!(c,
                                Element::Node(a) if a.kind() == NodeKind::Attribute && skip(a, self.source) == Skip::Item)) =>
                        {
                            Some(if node.kind() == NodeKind::Statement { Role::ProtectedItem } else { Role::OriginalExpression })
                        }
                        NodeKind::Statement if commented_binding(node) => Some(Role::ProtectedItem),
                        NodeKind::Statement => {
                            self.statement = Some((node, Body::Block));
                            if matches!(frame.body, Body::ClosureTail { .. }) {
                                body = Body::IfValue;
                            }
                            None
                        }
                        NodeKind::Item => {
                            let (item_body, role) = item_layout(node, self.source, &mut self.observed, self.rebound);
                            body = item_body;
                            if matches!(body, Body::Fields | Body::Enum | Body::LiteralItem | Body::Impl | Body::TypeAlias)
                                || commented_constant(node, self.source)
                            {
                                self.statement = Some((node, body));
                            }
                            role
                        }
                        NodeKind::Attribute if parent == NodeKind::Aggregate && skip(node, self.source) == Skip::Item => {
                            frame.skipped_element(&mut range.end);
                            Some(Role::OriginalExpression)
                        }
                        NodeKind::Attribute => {
                            if !frame.inspected_attributes {
                                self.directives.enter(frame.node, self.source)?;
                                frame.inspected_attributes = true;
                            }
                            if observable::attribute(node, self.rebound)
                                && !self.observed.is_some_and(|n| n.range().contains(&node.range().start))
                            {
                                return Err(node.range());
                            }
                            let inline = (matches!(frame.body, Body::TupleField | Body::FunctionPointer)
                                || matches!(parent, NodeKind::Parameter | NodeKind::Generics)
                                || parent == NodeKind::Field
                                    && matches!(
                                        frame.children.clone().find(|c| !matches!(c, Element::Token(Kind::Whitespace, _))),
                                        Some(Element::Token(Kind::BlockComment(Doc::None), _))
                                    ))
                                && node.text().starts_with(b"#[")
                                && type_width::single_attribute(frame.node, range.start);
                            let verbatim = self.directives.protects(Target::Attribute, node);
                            Some(Role::Attribute {
                                node: (!verbatim).then_some(node),
                                free: parent == NodeKind::Item
                                    && self.observed.is_some_and(|o| o.range() == frame.node.range())
                                    && observable::free_derive(frame.node, self.rebound)
                                        .is_some_and(|c| node.range().contains(&c)),
                                inline,
                                parameter: if inline && parent == NodeKind::Parameter {
                                    type_width::parameter(lim, frame.node)
                                } else { None },
                                field: (inline && frame.body == Body::TupleField)
                                    .then(|| type_width::flat(lim, frame.node, node.range().end))
                                    .flatten(),
                                parent,
                                // A named field needs its comma. Only style 2021 also reserves it on a variant.
                                comma: parent == NodeKind::Aggregate || parent == NodeKind::Field
                                    && (self.style == crate::StyleEdition::E2021
                                        || frame.node.children().any(|c| matches!(c, Element::Token(Kind::Punct(b':'), _)))),
                            })
                        }
                        NodeKind::Visibility if frame.body == Body::TupleField
                            && frame.node.child_nodes().any(|n| n.kind() == NodeKind::Attribute)
                            && frame.node.children().any(|c| matches!(c, Element::Token(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None), _))) => {
                            body = Body::CommentedVisibility;
                            None
                        }
                        NodeKind::PatternField => {
                            body = Body::Record;
                            None
                        }
                        NodeKind::Pattern if frame.body == Body::Match || frame.arm_pattern => {
                            body = Body::ArmPattern;
                            None
                        }
                        NodeKind::Expression if commented_closure(node) => Some(Role::OriginalExpression),
                        NodeKind::Expression
                            if parent == NodeKind::Statement && follows_attribute(frame.node, range.start) =>
                        {
                            body = Body::AttributedExpression;
                            None
                        }
                        NodeKind::Block
                            if parent == NodeKind::Expression
                                && node.text().strip_prefix(b"{").is_some_and(|tail| tail.trim_ascii_start() == b"}")
                                && (frame.body == Body::IfBranch
                                    || frame.node.children().any(|c| matches!(c,
                                        Element::Token(Kind::Keyword, r) if &self.source[r.start..r.end] == b"else"))) =>
                        {
                            body = Body::IfBranch;
                            None
                        }
                        NodeKind::Block if frame.body == Body::Function => {
                            body = Body::FunctionBlock;
                            None
                        }
                        NodeKind::Block if parent == NodeKind::LetChain
                            || parent == NodeKind::Binary && self.binary_groups.last().is_some_and(|n| n.kind() == NodeKind::LetChain)
                            || parent == NodeKind::Condition && self.source[range.end..].trim_ascii_start().starts_with(b"=>") => {
                            // Only the final block of a guard reserves room for the arm arrow.
                            let suffix = if parent == NodeKind::Condition { 5 } else { 0 };
                            if let Some(width) = chains::inline_block_width(lim, node)
                                .or_else(|| chains::block_tail(node).filter(|&n| chains::is_if(n)).and_then(|a0| short_if_width(lim, a0)))
                            {
                                body = Body::InlineTail { width: width + suffix, suffix, chained: false };
                            }
                            None
                        }
                        NodeKind::Block if frame.body == Body::Match && node.text()[1..].trim_ascii_start().starts_with(b"/")
                            && let Some(line) = block_comments(node) => {
                            let content = &node.text()[1..range.len()-1];
                            if content.trim_ascii().contains(&b'\n') {
                                body = Body::ArmComments;
                                None
                            } else {
                                Some(Role::ArmComments { line })
                            }
                        }
                        NodeKind::Block if frame.body == Body::Match => {
                            body = Body::MatchArm;
                            None
                        }
                        NodeKind::Block if parent == NodeKind::Statement
                            && !self.source[frame.node.range().start..range.start].trim_ascii_end().ends_with(b"=") => {
                            if let Some(width) = single_block_comment(lim, node) {
                                body = Body::InlineTail { width, suffix: 0, chained: false };
                            } else if (self.style == crate::StyleEdition::E2024
                                || !frame
                                    .node
                                    .child_nodes().any(|n| n.kind() == NodeKind::Attribute))
                                && let Some(width) = chains::block_tail(node)
                                    .and_then(|a0| chains::operand_width(lim, a0))
                                    .and_then(|w| u8::try_from(w).ok())
                                && usize::from(width) < lim.single
                            {
                                body = Body::LetElse(width);
                            }
                            None
                        }
                        NodeKind::Block if parent == NodeKind::Generics => {
                            if let Some(width) = type_width::const_tail(lim, node) {
                                // Reserve the separator or closing bracket of the generic list.
                                body = Body::InlineTail { width: width + 1, suffix: 1, chained: false };
                            }
                            None
                        }
                        NodeKind::Block if closure_block && let Some(width) = single_block_comment(lim, node) => {
                            body = Body::InlineTail { width, suffix: 0, chained: false };
                            None
                        }
                        NodeKind::Block if closure_block => {
                            let rest = &self.source[range.end..];
                            let tail = chains::single_tail_width(lim, node, true).or_else(|| {
                                let record = chains::block_tail(node)?;
                                record_closure_width(lim, record, rest).map(chains::line_width)
                            });
                            if let Some(width) = tail {
                                body = Body::ClosureTail { width, header: false };
                            } else if let Some(width) = chains::match_first_line(lim, node) {
                                // The punctuation after the last arm does not use space on the match line.
                                body = Body::ClosureTail { width: chains::line_width(width), header: true };
                            } else if self.style == crate::StyleEdition::E2021
                                && chains::block_tail(node).and_then(chains::multiline_loop) == Some(b"loop")
                                && !node.tokens().any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)))
                            {
                                body = Body::ClosureTail { width: 6, header: true };
                            }
                            None
                        }
                        NodeKind::Block
                            if matches!(parent, NodeKind::Aggregate | NodeKind::Postfix | NodeKind::Statement)
                                || parent == NodeKind::Item
                                    && (self.source[range.end..frame.node.range().end].trim_ascii() == b";"
                                        || item_head(frame.node, self.source) == b"const")
                                || parent == NodeKind::Expression
                                    && frame.body != Body::AttributedExpression
                                    && (frame.saw_pipe
                                        || matches!(
                                            item_head(frame.node, self.source),
                                            b"async" | b"unsafe" | b"const" | b"try"
                                        )) =>
                        {
                            if let Some(width) = chains::expression_block_width(lim, node, frame.node, self.style) {
                                let (suffix, chained) = closing_punctuation(lim, &self.source[range.end..], false, core::iter::empty());
                                body = Body::InlineTail { width: width + suffix, suffix, chained };
                            }
                            None
                        }
                        NodeKind::Type if frame.body == Body::Impl => {
                            let brace = self.source[range.end..frame.node.range().end]
                                .trim_ascii_start()
                                .starts_with(b"{");
                            self.impl_type =
                                type_width::flat(lim, node, range.start).map(|width| width + 2 * u8::from(brace));
                            None
                        }
                        NodeKind::Type if frame.body == Body::TypeAlias => {
                            body = Body::TypeAlias;
                            None
                        }
                        NodeKind::Where if matches!(frame.body, Body::Impl | Body::TraitAlias) => {
                            let tail = self.source[range.end..frame.node.range().end].trim_ascii();
                            if (frame.body == Body::TraitAlias || tail.strip_prefix(b"{").is_some_and(|s| s.trim_ascii() == b"}"))
                                && let Some(width) = type_width::single_where(lim, node, self.observed.is_some_and(|n| n.range().contains(&range.start)))
                            {
                                body = Body::SingleWhere(width);
                            }
                            None
                        }
                        NodeKind::Type if parent == NodeKind::Item && frame.body == Body::Function
                            || frame.body == Body::ReturnGroup => {
                            body = if type_width::grouped_result(node).is_some() {
                                Body::ReturnGroup
                            } else {
                                Body::ReturnType
                            };
                            None
                        }
                        NodeKind::TokenTree => Some(Role::Macro(
                            node,
                            parent == NodeKind::Item,
                            if self.directives.protects(Target::Macro, frame.node) {
                                macro_args::Layout::Skipped
                            } else {
                                macro_args::layout(frame.node, self.style)
                            },
                        )),
                        NodeKind::Binary | NodeKind::LetChain
                            if (!matches!(parent, NodeKind::Binary | NodeKind::LetChain)
                                || binary::operator(frame.node) != binary::operator(node))
                                && binary::commented_operator(node) => Some(Role::OriginalExpression),
                        NodeKind::Postfix
                            if (parent != NodeKind::Postfix || node.range().start != frame.node.range().start)
                                && chains::commented_method(node) => Some(Role::OriginalExpression),
                        NodeKind::Operator if parent == NodeKind::Binary && binary::assignment(node.text()) => {
                            Some(frame.following_node(&mut self.next_child).map_or(Role::Infix, |value| {
                                Role::ValueAfter(
                                    value,
                                    self.source[value.range().end..].trim_ascii_start().starts_with(b";"),
                                )
                            }))
                        }
                        NodeKind::Operator
                            if matches!(parent, NodeKind::Binary | NodeKind::LetChain)
                                && binary::breakable(node.text()) =>
                        {
                            Some(Role::Binary(*self.binary_groups.last().ok_or_else(|| range.clone())?))
                        }
                        NodeKind::Operator if parent == NodeKind::Binary && node.text() == b"as" => {
                            Some(Role::Binary(frame.node))
                        }
                        NodeKind::Operator if self.chain_comments.contains(&range.start) => continue,
                        NodeKind::Operator => Some(match parent {
                            NodeKind::Prefix => Role::Prefix,
                            NodeKind::Range if binary::operator(frame.node).is_some() => Role::Binary(frame.node),
                            NodeKind::Range => Role::Range,
                            NodeKind::Expression if frame.body == Body::Match && node.text() == b"." => Role::Punct(b'.'),
                            NodeKind::Postfix => Role::Postfix(frame.node),
                            _ => Role::Infix,
                        }),
                        NodeKind::Path | NodeKind::Type | NodeKind::Pattern | NodeKind::Literal
                            if node.single_token().is_some_and(chains::is_word)
                                && !(node.kind() == NodeKind::Literal && parent == NodeKind::Postfix
                                    && node.text().ends_with(b".")) => Some(Role::Word),
                        _ => None,
                    };
                    if let Some(role) = role {
                        return Ok(Some(Part {
                            role,
                            text: &self.source[range.clone()],
                            range,
                        }));
                    }
                    if node.kind() == NodeKind::Path && parent == NodeKind::Type {
                        body = Body::TypePath;
                    } else if node.kind() == NodeKind::Generics && matches!(parent, NodeKind::Path | NodeKind::Postfix)
                    {
                        body = Body::TypeArguments(parent == NodeKind::Postfix);
                    } else if node.kind() == NodeKind::Generics && parent == NodeKind::Item {
                        body = Body::TypeParameters(match frame.body {
                            Body::Function => GenericOwner::Function {
                                brace: !frame.node.text().ends_with(b";")
                                    && !frame.children.clone().any(|c|matches!(c,Element::Node(n) if n.kind()==NodeKind::Where && n.text()!=b"where")),
                            },
                            Body::Trait
                                if self.source[range.end..frame.node.range().end]
                                    .trim_ascii_start()
                                    .starts_with(b"=") =>
                            {
                                GenericOwner::TraitAlias
                            }
                            Body::Impl if self.style == crate::StyleEdition::E2021 => GenericOwner::Impl2021,
                            _ => GenericOwner::Item,
                        });
                    } else if node.kind() == NodeKind::Generics {
                        let keyword = frame
                            .node
                            .children()
                            .take_while(|c| !matches!(c, Element::Node(n) if n.range().start == range.start))
                            .filter_map(|c| match c {
                                Element::Token(Kind::Keyword, r) => Some(&self.source[r]),
                                _ => None,
                            })
                            .last();
                        body = match keyword {
                            Some(b"for" | b"unsafe") => Body::Binder,
                            Some(b"use") => Body::TypeArguments(false),
                            _ => body,
                        };
                    } else if node.kind() == NodeKind::Field && frame.body == Body::TupleFields {
                        body = Body::TupleField;
                    } else if node.kind() == NodeKind::Field
                        && node
                            .children()
                            .any(|c| matches!(c, Element::Token(Kind::Punct(b'('), _)))
                    {
                        body = Body::TupleFields;
                    } else if node.kind() == NodeKind::Type
                        && node.text().starts_with(b"(")
                        && node
                            .children()
                            .any(|c| matches!(c, Element::Token(Kind::Punct(b','), _)))
                    {
                        body = Body::TypeTuple;
                    } else if node.kind() == NodeKind::Aggregate && node.text().starts_with(b"(") {
                        body = parentheses(node);
                    } else if node.kind() == NodeKind::Aggregate && node.text().starts_with(b"[") {
                        body = Body::Array;
                    } else if node.kind() == NodeKind::Aggregate
                        && node
                            .children()
                            .any(|e| matches!(e, Element::Token(Kind::Punct(b'{'), _)))
                    {
                        body = Body::Record;
                    } else if node.kind() == NodeKind::Field
                        && node
                            .children()
                            .any(|e| matches!(e, Element::Token(Kind::Punct(b'{'), _)))
                    {
                        body = if frame.body == Body::Enum
                            && type_width::variant_width(lim, node).is_some_and(|width| width <= lim.variant)
                        {
                            Body::Record
                        } else {
                            Body::Fields
                        };
                    } else if node.kind() == NodeKind::Expression && item_head(node, self.source) == b"match" {
                        if keep_commented_match(lim, node, self.source, self.style) || arm_without_body(node) {
                            return Ok(Some(Part {
                                role: Role::OriginalExpression,
                                text: node.text(),
                                range,
                            }));
                        }
                        body = Body::Match;
                    } else if node.kind() == NodeKind::Expression
                        && item_head(node, self.source) == b"if"
                        && body != Body::AttributedExpression
                        && frame.body != Body::Match
                    {
                        if parent == NodeKind::Expression && item_head(frame.node, self.source) == b"if" {
                            body = Body::IfBranch;
                        } else if parent != NodeKind::Statement
                            || frame.body == Body::IfValue
                            || item_head(frame.node, self.source) == b"let"
                            || self.style == crate::StyleEdition::E2024
                                && frame.node.range().end == range.end
                                && self.source[range.end..].trim_ascii_start().starts_with(b"}")
                        {
                            body = Body::IfValue;
                        }
                    }
                    let wrapped = parent == NodeKind::Postfix
                        && node.range().start == frame.node.range().start
                        && match node.kind() {
                            NodeKind::Literal => node.text().ends_with(b"."),
                            // A try on the closure keeps its original precedence without a new pair.
                            NodeKind::Expression => {
                                !frame.node.text().ends_with(b"?")
                                    && node
                                        .children()
                                        .any(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _)))
                            }
                            _ => false,
                        };
                    if let Some(op) = binary::operator(node)
                        && binary::breakable(op)
                        && binary::operator(frame.node) != Some(op)
                    {
                        self.binary_groups.push(node);
                    }
                    let omit_pipe = body == Body::ArmPattern
                        && frame.body == Body::Match
                        && node.text().starts_with(b"|")
                        && self.observed.is_none_or(|n| range.start >= n.range().end);
                    let mut child = Frame::new(lim, node, body, wrapped);
                    if node.kind() == NodeKind::PatternField {
                        child.arm_pattern = self.stack.last().is_some_and(|f| f.arm_pattern);
                    }
                    if omit_pipe {
                        child.children.next();
                    } else if parent == NodeKind::Visibility
                        && node.kind() == NodeKind::Path
                        && self.edition == Edition::E2015
                        && node.text().starts_with(b"::")
                        && matches!(node.tokens().nth(2), Some((Kind::Ident | Kind::RawIdent, _)))
                        && self.observed.is_none_or(|n| range.start >= n.range().end)
                    {
                        child.children.nth(1);
                    }
                    self.stack.push(child);
                    if wrapped {
                        let start = node.range().start;
                        return Ok(Some(Part {
                            text: b"(",
                            range: start..start,
                            role: Role::Punct(b'('),
                        }));
                    }
                }
                Some(Element::Token(Kind::Whitespace, _)) => continue,
                Some(Element::Token(kind, mut range)) => {
                    let named = frame.after_path;
                    if !matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)) {
                        frame.after_path = false;
                    }
                    if parent == NodeKind::Pattern {
                        match kind {
                            Kind::Punct(b'{') => frame.body = Body::Record,
                            Kind::Punct(b'[') => frame.body = Body::Array,
                            Kind::Punct(b'(') => frame.body = Body::TypeTuple,
                            Kind::Punct(b'|') => frame.body = Body::Block,
                            _ => {}
                        }
                    }
                    if frame.body == Body::MacroDefinition
                        && matches!(&self.source[range.clone()], b"macro_rules" | b"macro")
                    {
                        let range = range.start..frame.node.range().end;
                        let item = self.stack.pop().expect("an active syntax frame").node;
                        return Ok(Some(Part {
                            text: &self.source[range.clone()],
                            range,
                            role: Role::MacroRules(item),
                        }));
                    }
                    if parent == NodeKind::Where
                        && kind == Kind::Keyword
                        && &self.source[range.clone()] == b"for"
                        && !self.observed.is_some_and(|n| n.range().contains(&range.start))
                        && let Some(rest) = type_width::after_empty_binder(frame.children.clone())
                    {
                        frame.children = rest;
                        continue;
                    }
                    // Remove the separator and the empty argument list as a unit.
                    if parent == NodeKind::Path
                        && kind == Kind::Punct(b':')
                        && self.source[range.end..].starts_with(b":<")
                        && !self.observed.is_some_and(|n| n.range().contains(&range.start))
                    {
                        let mut tail = frame.children.clone();
                        if matches!(tail.next(), Some(Element::Token(Kind::Punct(b':'), _)))
                            && matches!(tail.next(), Some(Element::Node(n)) if n.kind() == NodeKind::Generics && removable_angles(n, frame.body, self.source, self.edition))
                        {
                            frame.children = tail;
                            continue;
                        }
                    }
                    if kind == Kind::Punct(b'.') && (parent == NodeKind::Pattern || frame.body == Body::Record) {
                        let bytes = &self.source[range.start..frame.node.range().end];
                        if bytes.starts_with(b"..") {
                            let len = if bytes.starts_with(b"..=") || bytes.starts_with(b"...") {
                                3
                            } else {
                                2
                            };
                            for &b in &bytes[1..len] {
                                if !matches!(frame.children.next(), Some(Element::Token(Kind::Punct(c), _)) if c == b) {
                                    return Err(range);
                                }
                            }
                            return Ok(Some(Part {
                                text: &bytes[..len],
                                range: range.start..range.start + len,
                                role: if frame.body == Body::Record {
                                    Role::RecordRest
                                } else {
                                    Role::Range
                                },
                            }));
                        }
                    }
                    let role = match kind {
                        Kind::Bom => continue,
                        _ if frame.body == Body::CommentedVisibility && range.end == frame.node.range().end => {
                            Role::VisibilityEnd
                        }
                        Kind::Punct(b':') if parent == NodeKind::PatternField => frame
                            .following_node(&mut self.next_child)
                            .filter(|n| {
                                n.kind() == NodeKind::Pattern && (n.text().contains(&b'|') || n.text().contains(&b'{'))
                            })
                            .map_or(Role::Punct(b':'), Role::RecordValue),
                        Kind::Punct(b':') if frame.body == Body::Record && parent == NodeKind::Aggregate => frame
                            .following_node(&mut self.next_child)
                            .filter(|n| {
                                matches!(n.kind(), NodeKind::Path | NodeKind::Literal | NodeKind::Postfix)
                                    || n.kind() == NodeKind::Aggregate && n.text().ends_with(b"}")
                            })
                            .map_or(Role::Punct(b':'), Role::RecordValue),
                        Kind::Punct(b':')
                            if parent == NodeKind::Field
                                || parent == NodeKind::Item
                                    && matches!(item_head(frame.node, self.source), b"const" | b"static") =>
                        {
                            // A foreign static has no value and reserves only its semicolon (`rewrite_static`).
                            let item = parent == NodeKind::Item
                                && (item_head(frame.node, self.source) != b"static"
                                    || frame
                                        .node
                                        .children()
                                        .any(|c| matches!(c, Element::Token(Kind::Punct(b'='), _))));
                            frame
                                .following_node(&mut self.next_child)
                                .filter(|n| n.kind() == NodeKind::Type)
                                .map_or(Role::Punct(b':'), |ty| Role::DeclaredType { ty, item })
                        }
                        Kind::Punct(b':')
                            if parent == NodeKind::Where || matches!(frame.body, Body::TypeParameters(_)) =>
                        {
                            let observed = self.observed.is_some_and(|n| n.range().contains(&range.start));
                            Role::WhereColon(type_width::where_bounds(
                                lim,
                                frame.children.clone(),
                                self.source,
                                observed,
                                self.style,
                            ))
                        }
                        Kind::Punct(b'+')
                            if parent == NodeKind::Where || matches!(frame.body, Body::TypeParameters(_)) =>
                        {
                            Role::WhereBound
                        }
                        Kind::Punct(b':') if frame.body == Body::Trait => frame
                            .node
                            .children()
                            .find_map(|child| {
                                let end = match child {
                                    Element::Token(Kind::Punct(b'{'), r) => r.start,
                                    Element::Node(n) if n.kind() == NodeKind::Where => n.range().start,
                                    _ => return None,
                                };
                                type_width::flat_until(lim, frame.node, range.end, end)
                                    .map(|width| Role::TraitColon { width, end })
                            })
                            .unwrap_or(Role::Punct(b':')),
                        Kind::Literal(_) if parent == NodeKind::Postfix => {
                            // The lexer can put two tuple indices in one literal. Let each dot start a chain link.
                            let dot = self.source[range.clone()].iter().position(|&b| b == b'.');
                            if let Some(offset) = dot {
                                let end = range.start + offset.max(1);
                                if end < range.end {
                                    self.next_child = Some(Element::Token(kind, end..range.end));
                                }
                                range.end = end;
                            }
                            if dot == Some(0) {
                                Role::Postfix(frame.node)
                            } else {
                                Role::TupleIndex
                            }
                        }
                        Kind::Punct(b'@') if parent == NodeKind::Pattern => Role::Infix,
                        Kind::Keyword if parent == NodeKind::Statement && &self.source[range.clone()] == b"else" => {
                            Role::LetElse {
                                attributed: frame.node.text().starts_with(b"#"),
                            }
                        }
                        Kind::Keyword if parent == NodeKind::Type && &self.source[range.clone()] == b"fn" => {
                            frame.body = Body::FunctionPointer;
                            Role::Word
                        }
                        Kind::Keyword if frame.body == Body::Impl && &self.source[range.clone()] == b"impl" => {
                            self.control_brace = frame.node.children().find_map(|c| match c {
                                Element::Token(Kind::Punct(b'{'), r) => Some(r.start),
                                _ => None,
                            });
                            Role::Word
                        }
                        Kind::Punct(b'!') if frame.body == Body::Impl => {
                            let trait_width = frame
                                .following_node(&mut self.next_child)
                                .and_then(|n| type_width::flat(lim, n, n.range().start));
                            self.impl_type = Some(1 + trait_width.unwrap_or(0));
                            Role::Punct(b'!')
                        }
                        Kind::Keyword if frame.body == Body::Impl && &self.source[range.clone()] == b"for" => {
                            let mut suffix = 2;
                            let mut width = 0;
                            for child in frame.node.children() {
                                match child {
                                    Element::Node(n) if n.kind() == NodeKind::Type && n.range().start >= range.end => {
                                        width = type_width::flat(lim, n, n.range().start).unwrap_or(0)
                                    }
                                    Element::Node(n) if n.kind() == NodeKind::Where => suffix = 0,
                                    _ => {}
                                }
                            }
                            Role::ImplFor(width.saturating_add(suffix))
                        }
                        Kind::Keyword if parent == NodeKind::Path && &self.source[range.clone()] == b"as" => {
                            Role::Infix
                        }
                        Kind::Keyword if frame.body == Body::Match && &self.source[range.clone()] == b"if" => frame
                            .following_node(&mut self.next_child)
                            .map_or(Role::Word, Role::Guard),
                        Kind::Keyword if parent == NodeKind::Expression && &self.source[range.clone()] == b"in" => {
                            frame
                                .following_node(&mut self.next_child)
                                .map_or(Role::Word, |n| Role::ValueAfter(n, false))
                        }
                        Kind::Keyword if parent == NodeKind::Expression && &self.source[range.clone()] == b"try" => {
                            if frame.node.child_nodes().any(|n| n.kind() == NodeKind::Type) {
                                self.control_brace = chains::closure_tail(frame.node).map(|n| n.range().start);
                            }
                            Role::Word
                        }
                        Kind::Keyword
                            if parent == NodeKind::Expression
                                && matches!(
                                    &self.source[range.clone()],
                                    b"if" | b"while" | b"for" | b"loop" | b"match"
                                )
                                && (frame.body != Body::Match || &self.source[range.clone()] == b"match") =>
                        {
                            self.control_brace = frame.node.children().find_map(|c| match c {
                                Element::Token(Kind::Punct(b'{'), r) if frame.body == Body::Match => Some(r.start),
                                Element::Node(n) if frame.body != Body::Match && n.kind() == NodeKind::Block => {
                                    Some(n.range().start)
                                }
                                _ => None,
                            });
                            if frame.body == Body::IfValue
                                && range.start == frame.node.range().start
                                && let Some(width) = short_if_width(lim, frame.node)
                            {
                                Role::ShortIf {
                                    width,
                                    end: frame.node.range().end,
                                }
                            } else {
                                Role::Word
                            }
                        }
                        Kind::Punct(b'{')
                            if (parent == NodeKind::Item && matches!(frame.body, Body::Fields | Body::Enum)
                                || parent == NodeKind::Field && matches!(frame.body, Body::Record | Body::Fields))
                                && frame.field_end(false).is_some() =>
                        {
                            frame.body = Body::Fields;
                            Role::Brace(Body::EmptyFields)
                        }
                        Kind::Punct(b'{' | b'}') if parent == NodeKind::Block => Role::Brace(frame.body),
                        Kind::Punct(b'{' | b'}')
                            if parent == NodeKind::Item
                                || parent == NodeKind::Field && frame.body == Body::Fields
                                || parent == NodeKind::Expression && frame.body == Body::Match =>
                        {
                            Role::Brace(if frame.body == Body::Enum {
                                Body::Fields
                            } else {
                                frame.body
                            })
                        }
                        Kind::Keyword if parent == NodeKind::Where && &self.source[range.clone()] == b"where" => {
                            Role::WhereStart(match frame.body {
                                Body::SingleWhere(width) => Some((width, frame.node.range().end)),
                                _ => None,
                            })
                        }
                        Kind::Punct(b'=') if frame.body == Body::Trait => {
                            frame.body = Body::TraitAlias;
                            Role::TypeEquals {
                                width: type_width::alias_width(
                                    lim,
                                    frame.node,
                                    range.end,
                                    self.observed.is_some_and(|n| n.range().contains(&range.start)),
                                )
                                .unwrap_or(0),
                                after_where: false,
                            }
                        }
                        Kind::Punct(b'=') if frame.body == Body::TypeAlias && parent == NodeKind::Item => {
                            let width = frame.node.children().find_map(|c| match c {
                                Element::Node(n) if n.kind() == NodeKind::Type && n.range().start >= range.end => {
                                    type_width::flat(lim, n, n.range().start).filter(|&width| {
                                        usize::from(width) <= lim.call || !type_width::breaks_tuple(lim, n)
                                    })
                                }
                                _ => None,
                            });
                            let first_where = frame.node.children().find_map(|c| match c {
                                Element::Node(n) if n.kind() == NodeKind::Where => Some(n.range().start),
                                _ => None,
                            });
                            Role::TypeEquals {
                                width: width.unwrap_or(0),
                                after_where: first_where.is_some_and(|at| at > range.start),
                            }
                        }
                        Kind::Punct(b'=')
                            if matches!(
                                parent,
                                NodeKind::Let | NodeKind::Statement | NodeKind::Item | NodeKind::Field
                            ) =>
                        {
                            let value = frame.following_node(&mut self.next_child).or_else(|| {
                                frame.children.clone().find_map(|child| match child {
                                    Element::Node(n) => Some(n),
                                    _ => None,
                                })
                            });
                            value.map_or(Role::Punct(b'='), |n| Role::ValueAfter(n, parent != NodeKind::Let))
                        }
                        Kind::Punct(b'>') if frame.body == Body::Match => {
                            // Look through leading comments without consuming the tokens the renderer must print.
                            let tail = frame.following_node(&mut self.next_child).or_else(|| {
                                frame.children.clone().find_map(|child| match child {
                                    Element::Node(n) => Some(n),
                                    _ => None,
                                })
                            });
                            Role::ArmArrow(tail)
                        }
                        Kind::Punct(b':') if parent == NodeKind::Path && range.start == frame.node.range().start => {
                            Role::RootColon
                        }
                        Kind::Punct(b'<') if let Body::TypeParameters(owner) = frame.body => Role::ListOpen(
                            ListKind::Generics {
                                // A tuple type that takes several rows makes its parameter take several rows.
                                width: if type_width::breaks_tuple(lim, frame.node) {
                                    lim.over
                                } else {
                                    type_width::flat(lim, frame.node, range.start).unwrap_or(0)
                                },
                                owner,
                            },
                            false,
                        ),
                        Kind::Punct(b',') if matches!(frame.body, Body::TypeParameters(_)) => Role::ParametersComma,
                        Kind::Punct(b'>') if matches!(frame.body, Body::TypeParameters(_)) => Role::ParametersClose,
                        Kind::Punct(b'<') if let Body::TypeArguments(method) = frame.body => {
                            let mut group = type_width::Group::read(lim, frame.node, range.start, b'>', method);
                            let end = frame.node.range().end;
                            let tail = &self.source[end..];
                            let following = tail.trim_ascii_start();
                            if !method
                                && following.starts_with(b"(")
                                && let Some(call) = self.stack.iter().rev().nth(2)
                                && call.node.kind() == NodeKind::Postfix
                                && self.source[call.node.range().end..]
                                    .trim_ascii_start()
                                    .starts_with(b"?")
                            {
                                // An expression path shares its width with the try after the call.
                                group.width = group.width.saturating_add(1);
                            } else if following.starts_with(b"where")
                                || following
                                    .strip_prefix(b"for")
                                    .is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_whitespace))
                            {
                                // A where clause or the self type can start on a new line.
                                group.width = group.width.saturating_sub(1);
                            } else if tail.len() != following.len()
                                && following.starts_with(b",")
                                && self.observed.is_some_and(|n| end < n.range().end)
                            {
                                // A derive can distinguish `> ,` from joint punctuation.
                                group.width = group.width.saturating_add(1);
                            }
                            Role::ListOpen(ListKind::Types(group), false)
                        }
                        Kind::Punct(b'(') if frame.body == Body::ReturnGroup => {
                            let mut group = type_width::Group::read(lim, frame.node, range.start, b')', false);
                            group.width = 0;
                            group.trailing_comma = false;
                            Role::ListOpen(ListKind::Types(group), false)
                        }
                        Kind::Punct(b'(') if frame.body == Body::FunctionPointer => Role::ListOpen(
                            ListKind::Types(type_width::Group::function(lim, frame.node, range.start)),
                            false,
                        ),
                        Kind::Punct(b'(' | b'[') if parent == NodeKind::Pattern => {
                            let close = if frame.body == Body::Array { b']' } else { b')' };
                            let mut group = type_width::Group::pattern(
                                lim,
                                frame.children.clone(),
                                named,
                                frame.arm_pattern,
                                close,
                                self.style,
                            );
                            let after = self.source[frame.node.range().end..].trim_ascii_start();
                            if after.starts_with(b"in") {
                                group.width = group.width.saturating_add(2);
                            } else if named && after.starts_with(b"=") && !frame.arm_pattern {
                                // The list already reserves one column. A condition reserves both bytes of ` =`.
                                group.pattern_suffix = match self.stack.iter().rev().nth(1).map(|f| f.node.kind()) {
                                    Some(NodeKind::Let) => Some(1),
                                    Some(NodeKind::Statement) => Some(0),
                                    _ => None,
                                };
                            }
                            Role::ListOpen(ListKind::Types(group), false)
                        }
                        Kind::Punct(b'(') if frame.body == Body::TypeTuple || parent == NodeKind::Path => {
                            let group = if parent == NodeKind::Path {
                                type_width::Group::function(lim, frame.node, range.start)
                            } else {
                                type_width::Group::read(lim, frame.node, range.start, b')', false)
                            };
                            Role::ListOpen(ListKind::Types(group), false)
                        }
                        Kind::Punct(b',')
                            if frame.body == Body::TypeTuple
                                && self.source[range.end..].trim_ascii_start().starts_with(b"//") =>
                        {
                            Role::ElementComma(frame.children.clone())
                        }
                        Kind::Punct(b',')
                            if matches!(
                                frame.body,
                                Body::TypeTuple | Body::TypeArguments(_) | Body::FunctionPointer
                            ) || parent == NodeKind::Path =>
                        {
                            Role::ParametersComma
                        }
                        Kind::Punct(b'>') if matches!(frame.body, Body::TypeArguments(_)) => Role::ParametersClose,
                        Kind::Punct(b')')
                            if matches!(frame.body, Body::TypeTuple | Body::FunctionPointer | Body::ReturnGroup)
                                || parent == NodeKind::Path =>
                        {
                            Role::ParametersClose
                        }
                        Kind::Punct(b'(' | b')') if frame.body == Body::Group(true) => Role::GroupEdge,
                        Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
                            if let Body::Group(split) = frame.body
                                && (self.source[frame.node.range().start..range.start].trim_ascii_end() == b"("
                                    || self.source[range.end..frame.node.range().end].trim_ascii_start() == b")")
                                && !self.source[range.clone()].contains(&b'\n') =>
                        {
                            Role::GroupComment(split)
                        }
                        Kind::Punct(b'(') if frame.body == Body::Tuple => list_open(
                            lim,
                            ListKind::Tuple {
                                elements: Elements::Multiple,
                                packed: false,
                            },
                            frame.node,
                            range.end,
                            self.style,
                            &mut self.first_argument,
                        ),
                        Kind::Punct(b',') if frame.body == Body::Tuple => Role::ElementComma(frame.children.clone()),
                        Kind::Punct(b')') if frame.body == Body::Tuple => Role::TupleClose,
                        Kind::Punct(b'(') if frame.body == Body::TupleFields => {
                            let (width, vertical) = tuple_fields(lim, frame.children.clone(), self.source);
                            Role::ListOpen(ListKind::TupleFields { width }, vertical)
                        }
                        Kind::Punct(b',')
                            if frame.body == Body::TupleFields
                                || parent == NodeKind::Field && frame.body == Body::Record =>
                        {
                            Role::ElementComma(frame.children.clone())
                        }
                        Kind::Punct(b')') if frame.body == Body::TupleFields => Role::TupleClose,
                        Kind::Punct(b'[' | b'(' | b'&' | b'*') if parent == NodeKind::Type => Role::TypeOpen,
                        Kind::Punct(b'<') if parent == NodeKind::Path => Role::TypeOpen,
                        Kind::Punct(b'[') if parent == NodeKind::Postfix => Role::IndexOpen(frame.node),
                        Kind::Punct(b'[') if frame.body == Body::Array => {
                            if macro_args::repetition(frame.node) {
                                // An attribute can split a repeated vector. Its count never takes a comma.
                                let split = matches!(self.input, Input::MacroCall(_))
                                    && frame.node.range().end == self.source.len()
                                    && (frame.node.text()[1..].trim_ascii_start().starts_with(b"#")
                                        || chains::array_chain_breaks(lim, frame.node, 0));
                                Role::ListOpen(ListKind::Repeat, split)
                            } else if packed_literals(lim, frame.node) {
                                frame.body = Body::PackedArray;
                                Role::ListOpen(
                                    ListKind::Array {
                                        elements: Elements::Multiple,
                                        packed: true,
                                    },
                                    true,
                                )
                            } else {
                                list_open(
                                    lim,
                                    ListKind::Array {
                                        elements: Elements::Multiple,
                                        packed: false,
                                    },
                                    frame.node,
                                    range.end,
                                    self.style,
                                    &mut self.first_argument,
                                )
                            }
                        }
                        Kind::Punct(b',') if frame.body == Body::Array => Role::ElementComma(frame.children.clone()),
                        Kind::Punct(b']') if matches!(frame.body, Body::Array | Body::PackedArray) => Role::ArrayClose,
                        Kind::Punct(b';') if frame.body == Body::Array || parent == NodeKind::Type => {
                            Role::RepeatSeparator(frame.body == Body::Array)
                        }
                        Kind::Punct(b'(')
                            if (frame.body == Body::Function || parent == NodeKind::Postfix)
                                && self.source[range.end..].trim_ascii_start().starts_with(b")") =>
                        {
                            Role::EmptyCall(frame.node, frame.body == Body::Function)
                        }
                        Kind::Punct(b'(') if frame.body == Body::Function => list_open(
                            lim,
                            parameters(lim, frame.node),
                            frame.node,
                            range.end,
                            self.style,
                            &mut self.first_argument,
                        ),
                        Kind::Punct(b',') if frame.body == Body::Function => Role::ParametersComma,
                        Kind::Punct(b')') if frame.body == Body::Function => Role::ParametersClose,
                        Kind::Punct(b'{') if parent == NodeKind::Field && frame.body == Body::Record => {
                            Role::ListOpen(ListKind::Variant, false)
                        }
                        Kind::Punct(b'{') if frame.body == Body::Record => {
                            // A block in a const argument belongs to the path before the opening brace.
                            if frame
                                .node
                                .descendants()
                                .any(|n| n.kind() == NodeKind::Block && n.range().start >= range.end)
                            {
                                Role::ListOpen(ListKind::Record, true)
                            } else {
                                list_open(
                                    lim,
                                    ListKind::Record,
                                    frame.node,
                                    range.end,
                                    self.style,
                                    &mut self.first_argument,
                                )
                            }
                        }
                        Kind::Punct(b'}') if frame.body == Body::Record => Role::RecordClose,
                        Kind::Punct(b',') if frame.body == Body::Record => Role::RecordComma,
                        Kind::Punct(b'(') if parent == NodeKind::Postfix => list_open(
                            lim,
                            ListKind::Arguments {
                                packed: false,
                                match_block: false,
                            },
                            frame.node,
                            range.end,
                            self.style,
                            &mut self.first_argument,
                        ),
                        Kind::Punct(b',') if parent == NodeKind::Postfix => Role::ElementComma(frame.children.clone()),
                        Kind::Punct(b',') if parent == NodeKind::Field && frame.body != Body::Fields => {
                            Role::ListComma(false)
                        }
                        Kind::Punct(b')') if parent == NodeKind::Postfix => Role::CallClose,
                        Kind::Punct(b',') if parent == NodeKind::Where => Role::WhereComma,
                        Kind::Punct(b',') if parent == NodeKind::Expression && frame.body == Body::Match => {
                            Role::ArmComma {
                                after_block: frame.after_arm_block,
                            }
                        }
                        Kind::Punct(b',') if parent == NodeKind::Expression && frame.saw_pipe => {
                            Role::ClosureComma(frame.node.range().start)
                        }
                        Kind::Punct(b',')
                            if matches!(
                                parent,
                                NodeKind::Aggregate
                                    | NodeKind::Pattern
                                    | NodeKind::Type
                                    | NodeKind::Postfix
                                    | NodeKind::Generics
                                    | NodeKind::Item
                            ) =>
                        {
                            let first = !core::mem::replace(&mut frame.saw_comma, true);
                            let tuple = first
                                && matches!(parent, NodeKind::Aggregate | NodeKind::Pattern | NodeKind::Type)
                                && frame.node.text().starts_with(b"(");
                            if parent == NodeKind::Item
                                && matches!(frame.body, Body::Fields | Body::Enum)
                                && !frame.node.text().ends_with(b";")
                            {
                                Role::Punct(b',')
                            } else {
                                Role::ListComma(tuple)
                            }
                        }
                        Kind::Punct(b'+') if frame.body == Body::ReturnType => Role::ReturnBound,
                        Kind::Punct(b'+')
                            if matches!(frame.body, Body::TypeAlias | Body::TraitAlias) || parent == NodeKind::Type =>
                        {
                            Role::AssociatedBound(frame.node)
                        }
                        Kind::Punct(b'+') if frame.body == Body::Trait => Role::TraitBound,
                        Kind::Punct(b'+') if matches!(parent, NodeKind::Item | NodeKind::Type | NodeKind::Generics) => {
                            Role::Infix
                        }
                        Kind::Punct(b'>') if frame.body == Body::Binder => Role::BinderClose,
                        Kind::Punct(b'<' | b'>') if parent == NodeKind::Generics => Role::Generic,
                        Kind::Punct(b'|') if parent == NodeKind::Pattern && range.start != frame.node.range().start => {
                            let remaining = if core::mem::replace(&mut frame.saw_pipe, true) {
                                None
                            } else {
                                path_alternatives(lim, frame.node, range.start)
                            };
                            Role::Alternative {
                                arm: frame.arm_pattern,
                                remaining,
                                next: frame
                                    .following_node(&mut self.next_child)
                                    .and_then(|a0| alternative_width(lim, a0)),
                                end: frame.node.range().end,
                            }
                        }
                        Kind::Punct(b'|') if parent == NodeKind::Expression => {
                            if core::mem::replace(&mut frame.saw_pipe, true) {
                                let node = frame.node;
                                Role::ClosePipe(
                                    node,
                                    self.stack
                                        .iter()
                                        .rev()
                                        .nth(1)
                                        .is_some_and(|f| f.node.kind() == NodeKind::Prefix),
                                )
                            } else {
                                Role::OpenPipe(frame.node)
                            }
                        }
                        Kind::Punct(b'_') => Role::Word,
                        Kind::Punct(byte) => Role::Punct(byte),
                        Kind::LineComment(_) | Kind::BlockComment(_) | Kind::Shebang => Role::Comment(kind),
                        Kind::Frontmatter | Kind::Invalid => return Err(range),
                        _ => Role::Word,
                    };
                    return Ok(Some(Part {
                        role,
                        text: &self.source[range.clone()],
                        range,
                    }));
                }
                None => {
                    let end = frame.node.range().end;
                    if matches!(parent, NodeKind::Binary | NodeKind::LetChain)
                        && self
                            .binary_groups
                            .last()
                            .is_some_and(|n| n.range() == frame.node.range())
                    {
                        self.binary_groups.pop();
                    }
                    let wrapped = frame.wrapped;
                    let terminator = parent == NodeKind::Statement && needs_semicolon(frame.node, self.source);
                    self.stack.pop().expect("an active syntax frame");
                    // Style 2021 keeps a lone jump as the value of an arm, even after a leading comment.
                    if terminator
                        && !(self.style == crate::StyleEdition::E2021
                            && self.stack.last_mut().is_some_and(|parent| {
                                parent.body == Body::MatchArm
                                    && chains::block_tail(parent.node).is_some_and(|tail| is_jump(tail, self.source))
                            }))
                    {
                        return Ok(Some(Part {
                            text: b";",
                            range: end..end,
                            role: Role::Punct(b';'),
                        }));
                    }
                    if parent == NodeKind::Where {
                        return Ok(Some(Part {
                            text: b"",
                            range: end..end,
                            role: Role::WhereEnd,
                        }));
                    }
                    if wrapped {
                        return Ok(Some(Part {
                            text: b")",
                            range: end..end,
                            role: Role::Punct(b')'),
                        }));
                    }
                }
            }
        }
        Ok(None)
    }
}

/// Rustfmt keeps a closure when rewriting its header would lose a comment before the body.
fn commented_closure(node: SyntaxNode<'_>) -> bool {
    let mut pipes = 0;
    for child in node.children() {
        match child {
            Element::Token(Kind::Punct(b'|'), _) => pipes += 1,
            Element::Node(n) if !matches!(n.kind(), NodeKind::Parameter | NodeKind::Attribute | NodeKind::Generics) => {
                break;
            }
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) if pipes == 2 => return true,
            _ => {}
        }
    }
    false
}

/// Rustfmt returns a constant with a value unchanged when a comment stands before its semicolon.
/// It formats the other items and can lose their comment.
fn commented_constant(node: SyntaxNode<'_>, source: &[u8]) -> bool {
    let (mut before, mut last, mut value) = (None, None, false);
    for child in node.children() {
        let kind = match child {
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(kind, _) => Some(kind),
            Element::Node(_) => None,
        };
        value |= kind == Some(Kind::Punct(b'='));
        before = core::mem::replace(&mut last, kind);
    }
    value
        && last == Some(Kind::Punct(b';'))
        && matches!(before, Some(Kind::LineComment(_) | Kind::BlockComment(_)))
        && matches!(item_head(node, source), b"const" | b"static")
}

/// Rustfmt also returns a binding or an expression statement with such a comment unchanged. It formats a macro statement.
fn keeps_semicolon_comment(node: SyntaxNode<'_>, source: &[u8]) -> bool {
    match node.kind() {
        NodeKind::Item => commented_constant(node, source),
        NodeKind::Statement => !node
            .child_nodes()
            .next()
            .is_some_and(|value| macro_args::call_group(value).is_some()),
        _ => false,
    }
}

/// A comment at the binding operator belongs to the statement, outside the pattern and the value.
fn commented_binding(node: SyntaxNode<'_>) -> bool {
    if !node.text().starts_with(b"let") {
        return false;
    }
    let mut previous = None;
    for child in node.children() {
        let kind = match child {
            Element::Node(_) => None,
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(k, _) => Some(k),
        };
        let comment = |k| matches!(k, Some(Kind::LineComment(_) | Kind::BlockComment(_)));
        if previous == Some(Kind::Punct(b'=')) {
            return comment(kind);
        }
        if kind == Some(Kind::Punct(b'=')) && comment(previous) {
            return true;
        }
        previous = kind;
    }
    false
}

fn parameters(lim: crate::Limits, node: SyntaxNode<'_>) -> ListKind {
    let mut where_clause = false;
    let mut width = 0;
    let mut result = None;
    let mut flat = Some(0usize);
    let mut variadic = false;
    for child in node.children() {
        if let Element::Node(n) = child {
            match n.kind() {
                NodeKind::Type => {
                    let flat = type_width::flat(lim, n, n.range().start);
                    result = flat.filter(|&w| usize::from(w) <= lim.call || !type_width::breaks_tuple(lim, n));
                    // A multiline return type leaves no space for parameters beside the name.
                    width = if flat.is_some() && result.is_none() {
                        lim.max + 1
                    } else {
                        4 + flat.map_or_else(|| n.text().len(), usize::from)
                    };
                }
                NodeKind::Parameter => {
                    variadic = n.text().ends_with(b"...");
                    if n.text().contains(&b'/') && n.tokens().any(|(k, _)| matches!(k, Kind::LineComment(_))) {
                        flat = Some(lim.max + 1);
                    }
                    flat = flat.and_then(|sum| {
                        if sum > lim.max {
                            return Some(sum);
                        }
                        type_width::field(lim, n).map(|n| sum + usize::from(sum != 0) * 2 + usize::from(n))
                    });
                }
                NodeKind::Where => where_clause = true,
                _ => {}
            }
        }
    }
    // A declaration reserves its semicolon even when a where clause moves it to another line.
    let terminator = if node.text().ends_with(b";") {
        1
    } else {
        2 * usize::from(!where_clause)
    };
    ListKind::Parameters {
        where_clause,
        suffix: u8::try_from(width + terminator).unwrap_or(u8::MAX),
        flat: u8::try_from(flat.unwrap_or(0)).unwrap_or(u8::MAX),
        result,
        variadic,
    }
}

/// A record pattern that spans lines forces a separate closure argument and parameter list.
fn split_record_parameter(lim: crate::Limits, closure: SyntaxNode<'_>) -> bool {
    closure.children().any(|child| {
        let Element::Node(param) = child else { return false };
        param.kind() == NodeKind::Parameter
            && param.children().any(|part| {
                matches!(part, Element::Node(pattern) if pattern.kind() == NodeKind::Pattern
                    && multiline_record_pattern(lim, pattern))
            })
    })
}

/// A split return arrow aligns one column after the closure modifiers at block indentation.
fn closure_offset(lim: crate::Limits, node: SyntaxNode<'_>) -> usize {
    let start = node.range().start;
    node.children()
        .find_map(|child| match child {
            Element::Token(Kind::Punct(b'|'), r) => Some(r.start),
            _ => None,
        })
        .filter(|&end| end > start)
        .and_then(|end| type_width::flat_until(lim, node, start, end))
        .map_or(1, |width| usize::from(width) + 2)
}

/// A split signature must fit each parameter and leave room for the body after the final line.
fn move_signature(lim: crate::Limits, node: SyntaxNode<'_>, column: usize, indent: usize) -> Option<bool> {
    if node.range().len() <= lim.max.saturating_sub(column) / 3 {
        return None;
    }
    let ListKind::Parameters { flat, result, .. } = parameters(lim, node) else {
        return None;
    };
    let offset = closure_offset(lim, node);
    let width = offset + usize::from(flat) + result.map_or(5, |w| 8 + usize::from(w));
    if flat == 0 || column + width <= lim.max {
        return None;
    }
    let mut widest = 0;
    let mut first_line = 0;
    let mut last = 0;
    let mut count = 0;
    for child in node.children() {
        if let Element::Node(param) = child
            && param.kind() == NodeKind::Parameter
        {
            last = usize::from(type_width::field(lim, param)?);
            // A field with its own breaks has no single line width.
            if last > lim.max {
                return None;
            }
            if let Some(Element::Node(ty)) = param.children().last()
                && ty.kind() == NodeKind::Type
            {
                widest = widest.max(last);
                let limit = lim.max.saturating_sub(indent + offset + 5);
                let minimum = if last > limit {
                    let prefix = usize::from(type_width::flat_until(
                        lim,
                        param,
                        param.range().start,
                        ty.range().start,
                    )?);
                    type_width::inner_break(lim, ty, limit.saturating_sub(prefix) + 1)
                        .and_then(|at| type_width::flat_until(lim, param, param.range().start, at))
                        .map_or(last, usize::from)
                } else {
                    last
                };
                first_line = first_line.max(minimum);
            }
            count += 1;
        }
    }
    if count < 2 {
        return None;
    }
    // Moving a typed signature can save both a parameter break and a return arrow break.
    let below = indent + width <= lim.max;
    if (result.is_some() || count > 2) && below {
        return Some(!signature_splits_call(lim, node, indent));
    }
    // The last line includes its alignment. It must fit inside the space left for the closure.
    let fits = |start: usize, depth: usize, parameter: usize| {
        let end = match result {
            Some(w) => depth + offset + 3 + usize::from(w),
            None => start + offset + last + 1,
        };
        start + offset + parameter + 5 <= lim.max && start + end + 2 <= lim.max
    };
    if fits(column, indent - 4, widest) {
        return Some(false);
    }
    if below || fits(indent, indent, first_line) {
        return Some(true);
    }
    Some(false)
}

/// Four extra columns can split a method into more lines than the signature saves.
fn signature_splits_call(lim: crate::Limits, node: SyntaxNode<'_>, indent: usize) -> bool {
    let mut blocks = Stack::<usize, 4>::new();
    for part in node.descendants_pruned(|kind| matches!(kind, NodeKind::Item | NodeKind::TokenTree)) {
        let span = part.range();
        while blocks.pop_if(|&end| end <= span.start).is_some() {}
        if part.kind() == NodeKind::Block {
            blocks.push(span.end);
        } else if part.kind() == NodeKind::Statement
            && let Some(Element::Node(call)) = part.children().next()
            && call.kind() == NodeKind::Postfix
            && chains::method_call(call)
            && chains::tall_arguments(lim, call)
            && !chains::multiline_call(lim, call)
            && let Some(width) = chains::operand_width(lim, call)
            && (lim.max + 1..=lim.max + 4)
                .contains(&(indent + 4 * blocks.depth + width + usize::from(part.text().ends_with(b";"))))
        {
            return true;
        }
    }
    false
}

/// One block comment can share a line with both braces.
pub(super) fn single_block_comment(lim: crate::Limits, block: SyntaxNode<'_>) -> Option<u8> {
    let text = block.text().strip_prefix(b"{")?.strip_suffix(b"}")?.trim_ascii();
    if text.len() > lim.max - 4 || !text.starts_with(b"/*") {
        return None;
    }
    let mut children = block
        .children()
        .skip(1)
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
    let Element::Token(Kind::BlockComment(Doc::None), comment) = children.next()? else {
        return None;
    };
    (comment.len() == text.len()).then(|| chains::token_width(text).map(chains::line_width))?
}

/// Measure both branch expressions before putting either block on the condition line.
pub(super) fn short_if_width(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<u8> {
    let mut width = b"if  {  } else {  }".len();
    let mut blocks = 0;
    for child in node.children() {
        match child {
            Element::Node(n) if n.kind() == NodeKind::Condition => width += chains::operand_width(lim, n)?,
            Element::Node(n) if n.kind() == NodeKind::Block => {
                width += chains::operand_width(lim, chains::block_tail(n)?)?;
                blocks += 1;
            }
            Element::Token(Kind::Keyword | Kind::Whitespace, _) => {}
            _ => return None,
        }
    }
    // The short-if limit counts UTF-8 bytes. The surrounding line uses display columns.
    let bytes = if node.text().is_ascii() {
        width
    } else {
        let text = core::str::from_utf8(node.text()).ok()?;
        let extra = text.split_ascii_whitespace().try_fold(0, |total, word| {
            Some(total + word.len() - chains::token_width(word.as_bytes())?)
        })?;
        width + extra
    };
    u8::try_from(width).ok().filter(|_| blocks == 2 && bytes <= lim.single)
}

/// Only simple alternatives share a line. A minus sign belongs to the following literal.
fn alternative_width(lim: crate::Limits, pattern: SyntaxNode<'_>) -> Option<usize> {
    let mut width = 0;
    for child in pattern.children() {
        width += match child {
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(Kind::Punct(b'-' | b'(' | b')' | b'&'), _) => 1,
            Element::Node(n)
                if matches!(n.kind(), NodeKind::Literal | NodeKind::Path) && n.single_token().is_some() =>
            {
                chains::token_width(n.text())?
            }
            Element::Node(n) if n.kind() == NodeKind::Pattern => {
                usize::from(type_width::flat(lim, n, n.range().start)?)
            }
            _ => return None,
        };
    }
    Some(width)
}

fn path_alternatives(lim: crate::Limits, node: SyntaxNode<'_>, first: usize) -> Option<(usize, bool)> {
    let mut packed = true;
    let mut remaining = 0;
    let mut simple = true;
    for branch in node.child_nodes() {
        if let Some(width) = alternative_width(lim, branch) {
            packed &= width <= 20;
            if branch.range().start > first {
                remaining += 3 + width;
            }
        } else {
            simple = false;
            if branch
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b'{'), r) if wide_fields(lim, branch, r.end)))
            {
                return Some((lim.max + 1, false));
            }
        }
    }
    if simple {
        return Some((remaining, packed));
    }
    type_width::flat(lim, node, first + 1)
        .map(|width| (3 + usize::from(width), false))
        .or_else(|| {
            node.tokens()
                .any(|(k, _)| matches!(k, Kind::LineComment(_)))
                .then_some((lim.max + 1, false))
        })
}

fn follows_attribute(parent: SyntaxNode<'_>, start: usize) -> bool {
    parent.text().starts_with(b"#")
        && parent
            .children()
            .find(|child| match child {
                Element::Node(n) => n.kind() != NodeKind::Attribute,
                Element::Token(k, _) => !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)),
            })
            .is_some_and(|child| matches!(child, Element::Node(n) if n.range().start == start))
}

/// A line comment outside the expression needs both parentheses on separate lines.
/// Comments between an attribute and its expression belong to the expression.
fn parentheses(node: SyntaxNode<'_>) -> Body {
    let mut attribute = false;
    let mut split = false;
    for child in node.children() {
        match child {
            Element::Token(Kind::Punct(b','), _) => return Body::Tuple,
            Element::Node(n) => attribute = n.kind() == NodeKind::Attribute,
            Element::Token(Kind::LineComment(Doc::None), _) if !attribute => split = true,
            _ => {}
        }
    }
    Body::Group(split)
}

/// Rustfmt keeps a guard beside a long pattern only when the guard takes one row (`rewrite_guard`). A call or a chain
/// inside the line limit can still take more rows when it passes the width of its heuristic. The check lays out the
/// guard as one row of a statement. A line comment always takes its own row.
fn guard_rows(condition: SyntaxNode<'_>, options: Options, edition: Edition) -> bool {
    let text = condition.text();
    let mut code = b"fn f() {\n    ".to_vec();
    for token in rsc_syntax::lex(text, edition) {
        match token.kind {
            Kind::Whitespace => code.push(b' '),
            Kind::LineComment(_) => return true,
            _ => code.extend_from_slice(&text[token.range]),
        }
    }
    code.extend_from_slice(b";\n}\n");
    let tree = rsc_syntax::parse(&code, edition);
    !tree.diagnostics().iter().any(|d| d.rejects_parse())
        && layout(&tree, options, 0, Vec::new(), Input::File, Directives::default())
            .is_ok_and(|out| out.iter().filter(|&&b| b == b'\n').count() > 3)
}

/// Keep one pair around an expression. Tuples and comments have their own delimiters.
pub(super) fn nested_group(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if !node.text().strip_prefix(b"(")?.trim_ascii_start().starts_with(b"(") {
        return None;
    }
    let mut parts = node
        .children()
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
    let (
        Some(Element::Token(Kind::Punct(b'('), _)),
        Some(Element::Node(inner)),
        Some(Element::Token(Kind::Punct(b')'), _)),
        None,
    ) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if inner.kind() != NodeKind::Aggregate || !inner.text().starts_with(b"(") {
        return None;
    }
    let mut value = false;
    for child in inner.children() {
        match child {
            Element::Token(Kind::Punct(b','), _) => return None,
            Element::Node(_) => value = true,
            _ => {}
        }
    }
    value.then_some(inner)
}

/// A comment-only block can share its first line with the opening brace.
fn block_comments(block: SyntaxNode<'_>) -> Option<bool> {
    let mut line = false;
    for child in block.children() {
        match child {
            Element::Token(Kind::Whitespace | Kind::Punct(b'{' | b'}') | Kind::BlockComment(Doc::None), _) => {}
            Element::Token(Kind::LineComment(Doc::None), _) => line = true,
            _ => return None,
        }
    }
    Some(line)
}

/// The grammar permits an arm without a body, such as a never pattern. Rustfmt keeps such a match unchanged. A comma
/// after the last such arm is a syntax error unless its pattern holds `!`.
fn arm_without_body(node: SyntaxNode<'_>) -> bool {
    let mut children = node
        .children()
        .filter(|c| {
            !matches!(
                c,
                Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _)
            )
        })
        .peekable();
    while let Some(child) = children.next() {
        if matches!(child, Element::Node(n) if matches!(n.kind(), NodeKind::Pattern | NodeKind::Condition))
            && matches!(children.peek(), Some(Element::Token(Kind::Punct(b',' | b'}'), _)))
        {
            return true;
        }
    }
    false
}

/// Keep the match if a guard cannot fit or rewriting alternatives would drop a comment.
fn keep_commented_match(lim: crate::Limits, node: SyntaxNode<'_>, source: &[u8], style: crate::StyleEdition) -> bool {
    if !node.text().contains(&b'/') {
        return false;
    }
    let mut after_arrow = false;
    for child in node.children() {
        match child {
            Element::Token(Kind::Whitespace, _) => {}
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), range) if after_arrow => {
                if source[range].windows(2).any(|w| w == b"=>") {
                    return true;
                }
            }
            Element::Node(n) if n.kind() == NodeKind::Pattern && n.text().contains(&b'|') => {
                if n.children().any(|c| {
                    matches!(c, Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), r)
                        if source[n.range().start..r.start].trim_ascii_end().ends_with(b"|")
                            || source[r.end..n.range().end].trim_ascii_start().starts_with(b"|"))
                }) {
                    return true;
                }
            }
            Element::Node(n) if n.kind() == NodeKind::Condition => {
                if n.range().len() > lim.max - 3
                    && n.text().rsplit(|&b| b == b'\n').next().is_some_and(|s| s.len() > lim.max - 3)
                    && n.children().any(|c| matches!(c, Element::Node(v) if v.kind() == NodeKind::Binary && binary::commented_operator(v)))
                {
                    return true;
                }
            }
            _ => {
                after_arrow =
                    style == crate::StyleEdition::E2021 && matches!(child, Element::Token(Kind::Punct(b'>'), _));
            }
        }
    }
    false
}

fn is_jump(expr: SyntaxNode<'_>, source: &[u8]) -> bool {
    expr.kind() == NodeKind::Expression && matches!(item_head(expr, source), b"return" | b"break" | b"continue")
}

fn needs_semicolon(statement: SyntaxNode<'_>, source: &[u8]) -> bool {
    !statement.text().ends_with(b";")
        && statement
            .children()
            .any(|e| matches!(e, Element::Node(expr) if is_jump(expr, source)))
}

fn item_head<'s>(node: SyntaxNode<'s>, source: &'s [u8]) -> &'s [u8] {
    node.children()
        .find_map(|c| match c {
            Element::Token(Kind::Ident | Kind::Keyword, range) => Some(&source[range]),
            _ => None,
        })
        .unwrap_or_default()
}

/// An opaque parameter uses a different bound indentation from a type alias or a return type.
fn opaque_parameter(node: SyntaxNode<'_>, source: &[u8]) -> bool {
    node.kind() == NodeKind::Type
        && item_head(node, source) == b"impl"
        && source[..node.range().start].trim_ascii_end().ends_with(b":")
}

/// Rustfmt keeps the source when both comment forms share the line with the equals sign.
fn mixed_initializer(source: &[u8], comment: Range<usize>) -> bool {
    let horizontal = |b: &u8| matches!(b, b' ' | b'\t');
    let before = source[..comment.start].iter().rev().find(|b| !horizontal(b));
    let mut after = source[comment.end..].iter().skip_while(|b| horizontal(b));
    before == Some(&b'=') && after.next() == Some(&b'/') && after.next() == Some(&b'/')
}

/// A block or a conditional must fit on one line to share the comment's line.
fn initializer_width(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<usize> {
    match value.kind() {
        NodeKind::Block => chains::inline_block_width(lim, value).map(|w| 4 + usize::from(w)),
        NodeKind::Expression if value.text().starts_with(b"if") => short_if_width(lim, value).map(usize::from),
        _ => chains::operand_width(lim, value),
    }
}

fn item_layout<'s>(
    node: SyntaxNode<'s>,
    source: &'s [u8],
    observed: &mut Option<SyntaxNode<'s>>,
    rebound: observable::Rebound,
) -> (Body, Option<Role<'s>>) {
    let mut head: Option<&[u8]> = None;
    let mut import = true;
    let mut function = false;
    let mut trait_comment = false;
    for child in node.children() {
        match child {
            Element::Node(n) if n.kind() == NodeKind::Attribute => {
                match skip(n, source) {
                    Skip::Item => return (Body::Block, Some(Role::SkippedItem(node))),
                    Skip::Scoped => import = false,
                    Skip::None => {}
                }
                if observable::attribute(n, rebound) {
                    import = false;
                    if observed.is_none_or(|outer| outer.range().end <= node.range().start) {
                        *observed = Some(node);
                    }
                }
            }
            Element::Node(n) if n.kind() == NodeKind::Visibility => {}
            // Rustfmt retains the declaration if rebuilding its supertraits would drop a comment.
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) if head == Some(b"trait") => {
                trait_comment = true;
            }
            Element::Node(n) if trait_comment && n.kind() == NodeKind::Path => {
                return (Body::Block, Some(Role::ProtectedItem));
            }
            Element::Node(n) if n.kind() == NodeKind::Literal && matches!(head, Some(b"const" | b"static")) => {
                return (Body::LiteralItem, None);
            }
            Element::Node(n) if function && observable::function_body(n, rebound) => {
                if observed.is_none_or(|outer| outer.range().end <= node.range().start) {
                    *observed = Some(node);
                }
                import = false;
            }
            Element::Token(Kind::Whitespace, _) => {}
            Element::Token(Kind::BlockComment(_), range)
                if matches!(head, Some(b"const" | b"static")) && mixed_initializer(source, range.clone()) =>
            {
                return (Body::Block, Some(Role::ProtectedItem));
            }
            Element::Token(Kind::Ident | Kind::Keyword, range) => {
                let word = &source[range];
                if head == Some(b"extern")
                    && word == b"crate"
                    && node.text().starts_with(b"extern")
                    && !node.text().contains(&b'/')
                    && observed.is_none_or(|n| n.range().end <= node.range().start)
                {
                    return (Body::Block, Some(Role::Import(node, ImportKind::ExternCrate)));
                }
                if head.is_none() || matches!(word, b"impl" | b"trait") {
                    if word == b"use" {
                        // An import that a macro can read, or one with a comment inside a name, keeps its source.
                        let role = match Import::comments(node).filter(|_| import) {
                            Some(commented) => Role::Import(node, ImportKind::Use { commented }),
                            None => Role::ProtectedItem,
                        };
                        return (Body::Block, Some(role));
                    }
                    if matches!(word, b"macro_rules" | b"macro") {
                        return (Body::MacroDefinition, None);
                    }
                    head = Some(word);
                }
                function |= word == b"fn";
            }
            _ => import = false,
        }
    }
    // Rustfmt retains a declaration with default field values. A discriminant has no field type.
    if matches!(head, Some(b"struct" | b"enum" | b"union"))
        && node.text().contains(&b'=')
        && node.descendants().any(|field| {
            field.kind() == NodeKind::Field
                && field
                    .children()
                    .skip_while(|c| !matches!(c, Element::Node(n) if n.kind() == NodeKind::Type))
                    .any(|c| matches!(c, Element::Token(Kind::Punct(b'='), _)))
        })
    {
        return (Body::Block, Some(Role::ProtectedItem));
    }
    let body = match head {
        Some(b"impl") => Body::Impl,
        Some(b"mod") => Body::Module,
        Some(b"struct")
            if node
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b'('), _))) =>
        {
            Body::TupleFields
        }
        Some(b"enum") => Body::Enum,
        Some(b"struct" | b"union") => Body::Fields,
        Some(b"type") => Body::TypeAlias,
        Some(b"trait") => Body::Trait,
        _ if function => Body::Function,
        _ => Body::Block,
    };
    (body, None)
}

pub(super) fn file<'s>(tree: &'s SyntaxTree<'_>, options: Options) -> LayoutResult<Cow<'s, [u8]>> {
    if tree.root().kind() != NodeKind::File {
        return Err(tree.root().range());
    }
    // A range without a layout keeps the source of its innermost statement or item. The other code gets its layout.
    let mut kept = Vec::new();
    loop {
        match layout(tree, options, 0, kept.clone(), Input::File, Directives::default()) {
            Ok(out) => {
                return Ok(crate::output::line_ends(
                    out,
                    tree.source(),
                    tree.edition(),
                    options.newline_style,
                ));
            }
            Err(range) if kept.len() < 8 => {
                kept.push(holder(tree.root(), &range).filter(|r| !kept.contains(r)).ok_or(range)?)
            }
            Err(range) => return Err(range),
        }
    }
}

/// The innermost statement or item that holds the range.
fn holder(mut node: SyntaxNode<'_>, range: &Range<usize>) -> Option<Range<usize>> {
    let mut found = None;
    while let Some(child) = node
        .child_nodes()
        .find(|n| n.range().start <= range.start && range.end <= n.range().end)
    {
        if matches!(child.kind(), NodeKind::Item | NodeKind::Statement) {
            found = Some(child.range());
        }
        node = child;
    }
    found
}

#[derive(Clone, Copy)]
enum Input {
    File,
    /// A macro group, with the width that a call around the macro leaves from the opening delimiter of the group.
    MacroCall(Option<usize>),
    Observed,
}

fn layout<'s>(
    tree: &'s SyntaxTree<'_>,
    options: Options,
    depth: usize,
    kept: Vec<Range<usize>>,
    input: Input,
    directives: Directives<'s>,
) -> LayoutResult<Cow<'s, [u8]>> {
    let source = tree.source();
    let root = tree.root();
    let next_hash = source.iter().position(|&b| b == b'#').unwrap_or(source.len());
    let mut observed = matches!(input, Input::Observed).then_some(root);
    let mut rebound = observable::Rebound::read(root, source);
    // A part of a file does not hold the imports of the file.
    rebound.test |= !matches!(input, Input::File);
    if observed.is_none() && next_hash < source.len() {
        for child in root.children() {
            if let Element::Node(n) = child
                && observable::inner(n)
            {
                if skip(n, source) == Skip::Item {
                    return Ok(Cow::Borrowed(source));
                }
                if observable::attribute(n, rebound) {
                    observed = Some(root);
                }
            }
        }
    }
    let lim = crate::Limits::new(options.width);
    let frame = Frame::new(lim, root, Body::Block, false);
    let mut parts = Parts {
        observed,
        input,
        kept,
        ..Parts::new(frame, 0, tree.edition(), options.style_edition, rebound, directives)
    };
    render(source, &mut parts, options, depth)
}

struct Lines<'s> {
    bytes: Output<'s>,
    edition: Edition,
    style: crate::StyleEdition,
    options: Options,
    lim: crate::Limits,
    // Source end and output column of the current group of trailing comments.
    comments: (usize, usize),
    type_depth: usize,
    start: usize,
    depth: usize,
    // The width that a call around a macro leaves from the opening delimiter of this macro group.
    group_room: Option<usize>,
    // The skip directives around the current macro group.
    directives: Directives<'s>,
    // A trial keeps the value beside its operator.
    beside: bool,
}

impl<'s> Lines<'s> {
    fn new(source: &'s [u8], edition: Edition, options: Options) -> Self {
        Self {
            bytes: Output::new(source),
            edition,
            style: options.style_edition,
            options,
            lim: crate::Limits::new(options.width),
            comments: (0, 0),
            type_depth: 0,
            start: 0,
            depth: 0,
            group_room: None,
            directives: Directives::default(),
            beside: false,
        }
    }

    /// The width that a call leaves for a nested argument from `open`, the end of an opening delimiter
    /// (`last_item_shape` of rustfmt). The call around a macro leaves that width to the group of the macro.
    fn nested_room(&self, lists: &Lists, open: usize) -> Option<usize> {
        match lists.last() {
            Some(outer) => outer.nested_room(self.lim, open, self.start),
            None => self.group_room.map(|room| room.saturating_sub(1)),
        }
    }

    fn script_header(&mut self, source: &[u8], header: Range<usize>) {
        let tail = &source[header.end..];
        self.raw(&source[header]);
        self.line();
        // Keep blank lines before the Rust body. Discard trailing whitespace in a script with no body.
        let body = tail.trim_ascii_start();
        if !body.is_empty() {
            for _ in tail[..tail.len() - body.len()].iter().filter(|&&b| b == b'\n').skip(1) {
                self.bytes.push(b'\n');
            }
            self.start = self.bytes.len();
        }
    }

    // A split path charges its final row against the width at the start of the call.
    fn path_room(&self, lists: &Lists, suffix: usize) -> usize {
        let lim = self.lim;
        let mut parents = lists.iter().rev();
        if let Some(ListLayout::Horizontal { start, .. }) = parents.next().map(|list| &list.layout)
            && *start < self.start
        {
            let line = self.bytes[..*start]
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |i| i + 1);
            let column = chains::row_width(&self.bytes[line..*start]);
            let room = lim.max.saturating_sub(column + suffix);
            // The enclosing call still needs its closing parenthesis inside the argument limit.
            return parents
                .next()
                .and_then(|outer| outer.nested_room(lim, *start, line))
                .map_or(room, |left| left.saturating_sub(1).min(room));
        }
        lim.max.saturating_sub(self.depth * 4 + suffix)
    }

    fn extendable(&self) -> bool {
        let tail = self.bytes[self.start..].trim_ascii_start();
        tail.ends_with(b"\"#")
            || tail
                .iter()
                .all(|b| matches!(b, b'(' | b')' | b']' | b'}' | b'?' | b'>'))
    }

    fn at_start(&self) -> bool {
        self.start == self.bytes.len()
    }

    /// The row ends a multiline item. Rustfmt keeps one space before its comment and starts no group there.
    fn continued(&self) -> bool {
        let row = self.bytes[self.start..].trim_ascii_start();
        matches!(row.first(), Some(b')' | b']' | b'}')) || row.starts_with(b".") && !row.starts_with(b"..")
    }

    fn column(&self) -> usize {
        if self.at_start() {
            self.depth * 4
        } else {
            self.bytes.len() - self.start
        }
    }

    /// Align the declaration and comment lines. Preserve the indentation of intervening attributes.
    /// Only whitespace between direct children can start a new header line.
    fn skipped_item(&mut self, node: SyntaxNode<'_>, previous: Option<&Part<'_>>, source: &[u8]) {
        let mut content = node.range().start;
        let mut start = content;
        let mut align = true;
        let mut line_comment = false;
        if let Some(prev) = previous.filter(|p| matches!(p.role, Role::Comment(_)))
            && let Some(nl) = source[prev.range.end..content].iter().rposition(|&b| b == b'\n')
        {
            start = prev.range.end + nl + 1;
            align = false;
        }
        for child in node.children() {
            match child {
                Element::Token(Kind::Whitespace, span) => {
                    if let Some(nl) = source[span.clone()].iter().rposition(|&b| b == b'\n') {
                        if align {
                            let row = &source[content..span.start];
                            self.write(if line_comment { row.trim_ascii_end() } else { row });
                        } else {
                            self.raw(&source[start..span.start]);
                        }
                        for _ in source[span.clone()].iter().filter(|&&b| b == b'\n') {
                            self.bytes.push(b'\n');
                        }
                        self.start = self.bytes.len();
                        start = span.start + nl + 1;
                        content = span.end;
                        align = false;
                        line_comment = false;
                    }
                }
                Element::Node(n) if n.kind() == NodeKind::Attribute => align |= n.text().starts_with(b"/"),
                Element::Token(kind @ (Kind::LineComment(_) | Kind::BlockComment(_)), _) => {
                    align = true;
                    line_comment = kind == Kind::LineComment(Doc::None);
                }
                _ => break,
            }
        }
        self.write(&source[content..node.range().end]);
    }

    /// Indent a braced expansion only at existing row boundaries.
    fn braced_rule(&mut self, call: &macro_args::RuleCall<'_>) -> Option<()> {
        let head = call.head.strip_suffix(b"{")?.trim_ascii_end();
        let mut rows = macro_args::rows(call.group);
        if rows.next()?.text != b"{" {
            return None;
        }
        self.write(call.head);
        if head.ends_with(b"!") {
            // Shift a single literal relative to the closing brace. All bytes inside the literal stay fixed.
            let mut parts = call
                .group
                .children()
                .skip(1)
                .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
            let Element::Token(Kind::Literal(_), _) = parts.next()? else {
                return None;
            };
            if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b'}'), _))) {
                return None;
            }
            let indent = rows.next()?.indent?;
            let close = rows.last()?;
            if close.text != b"}" {
                return None;
            }
            self.line();
            self.bytes.spaces(self.depth * 4 + indent.saturating_sub(close.indent?));
            self.raw(call.args());
        } else {
            // Each complete field owns one row. Keep its punctuation and any final rest pattern.
            let mut fields = rows.peekable();
            while let Some(row) = fields.next() {
                if fields.peek().is_none() {
                    if row.text != b"}" {
                        return None;
                    }
                    break;
                }
                if row.indent.is_none() || row.text != b".." && !row.text.ends_with(b",") {
                    return None;
                }
                self.line();
                self.bytes.spaces((self.depth + 1) * 4);
                self.raw(row.text);
            }
        }
        self.line();
        self.write(b"}");
        Some(())
    }

    fn rule_call(&mut self, call: &macro_args::RuleCall<'_>) -> Option<()> {
        let lim = self.lim;
        if call.head.ends_with(b"{") {
            return self.braced_rule(call);
        }
        if call.group.range().len() > lim.call + 2
            && let Some(path) = call.head.strip_suffix(b"!(")
            && !macro_args::is_stringify(path)
        {
            // The array owns both brackets and its final comma. The call contributes only its parentheses.
            if let Some(Element::Node(array)) = call.group.children().nth(1)
                && array.text().starts_with(b"[")
                && array.range().len() == call.group.range().len() - 2
                && let Some(shape) = macro_args::Shape::read(lim, array)
                && (self.style == crate::StyleEdition::E2024 && shape.wraps_arguments
                    || self.column() + call.head.len() + shape.width + 2 > lim.max)
            {
                self.write(call.head);
                write_macro_arguments(self, array, macro_args::Layout::Array, shape, true).ok()?;
                self.write(b")");
                return Some(());
            }
            if macro_args::Shape::read(lim, call.group).is_some_and(|shape| shape.wraps_arguments) {
                self.write(&call.head[..call.head.len() - 1]);
                return write_arguments(self, call.group, macro_args::Layout::Separate, true).ok();
            }
        }
        self.write(call.head);
        self.write(call.args());
        self.write(b")");
        Some(())
    }

    /// A literal or one metavariable needs no expression rewrite.
    fn simple_expansion(&mut self, body: SyntaxNode<'_>) -> Option<()> {
        let mut parts = body
            .children()
            .skip(1)
            .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
        match parts.next()? {
            Element::Token(Kind::Punct(b'}'), _) => return Some(()),
            Element::Token(Kind::Literal(_), _) => {}
            Element::Token(Kind::Punct(b'$'), _) if matches!(parts.next(), Some(Element::Token(Kind::Ident, _))) => {}
            _ => return None,
        }
        if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b'}'), _))) {
            return None;
        }
        self.line();
        self.write(body.text()[1..body.text().len() - 1].trim_ascii());
        self.line();
        Some(())
    }

    /// Write one expansion. The rule list owns the closing delimiter and separator.
    fn rule_expansion(&mut self, body: SyntaxNode<'_>, source: &[u8]) -> Option<()> {
        let lim = self.lim;
        if self.simple_expansion(body).is_some() {
            return Some(());
        }
        let mut parts = body
            .children()
            .skip(1)
            .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)))
            .peekable();
        if let Some(Element::Node(block)) = parts.peek()
            && block.text().starts_with(b"{")
        {
            let block = *block;
            parts.next();
            if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b'}'), _))) {
                return None;
            }
            // The inner block owns a single expression. The matcher does not reduce its width.
            let inner = block.text()[1..block.range().len() - 1].trim_ascii();
            if !inner.is_empty()
                && !inner.contains(&b'\n')
                && block.tokens().all(|(kind, r)| match kind {
                    Kind::Punct(b'$') => source[r.end..]
                        .trim_ascii_start()
                        .first()
                        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_'),
                    Kind::Punct(b':') => source[..r.start].ends_with(b":") || source.get(r.end) == Some(&b':'),
                    Kind::LineComment(_) | Kind::BlockComment(_) | Kind::Punct(b';' | b'#' | b'@' | b'=') => false,
                    Kind::Punct(b'{' | b'}') => r.start == block.range().start || r.end == block.range().end,
                    _ => true,
                })
                && chains::token_width(inner).is_some_and(|width| (self.depth - 1) * 4 + width + 4 <= lim.max)
            {
                if self.style == crate::StyleEdition::E2024 {
                    self.write(b"{ ");
                    self.write(inner);
                    self.write(b" }");
                } else {
                    self.write(b"{");
                    self.line();
                    self.write(inner);
                    self.line();
                    self.bytes.spaces((self.depth - 1) * 4);
                    self.write(b"}");
                }
                return Some(());
            }
            // Preserve a block of statements without abandoning a previous arm's expression layout.
            if inner.starts_with(b"let ")
                && inner.contains(&b'\n')
                && !block
                    .tokens()
                    .any(|(kind, r)| kind == Kind::Punct(b'$') && source[r.end..].trim_ascii_start().starts_with(b"("))
                && body.text().starts_with(b"{{")
                && body.text().ends_with(b"}}")
            {
                self.write(block.text());
                return Some(());
            }
            // A single short record fits between the two pairs of expansion braces.
            let mut fields = block
                .children()
                .skip(1)
                .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
            let (
                Some(Element::Token(Kind::Ident, name)),
                Some(Element::Node(record)),
                Some(Element::Token(Kind::Punct(b';'), _)),
                Some(Element::Token(Kind::Punct(b'}'), _)),
            ) = (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return None;
            };
            if !record.text().starts_with(b"{") {
                return None;
            }
            let mut flat = Vec::new();
            macro_args::flatten(record, &mut flat)?;
            if flat.len() > lim.record + 4 || self.depth * 4 + name.len() + flat.len() + 2 > lim.max {
                return None;
            }
            self.write(b"{");
            self.line();
            self.write(&source[name]);
            self.space();
            self.write(&flat);
            self.write(b";");
            self.line();
            self.depth -= 1;
            self.write(b"}");
            self.depth += 1;
            return Some(());
        }
        while let Some(Element::Token(Kind::LineComment(Doc::None), r)) =
            parts.next_if(|e| matches!(e, Element::Token(Kind::LineComment(Doc::None), _)))
        {
            self.line();
            self.write(&source[r]);
        }
        if matches!(parts.peek(), Some(Element::Token(Kind::Keyword, r))
            if matches!(&source[r.clone()], b"type" | b"const" | b"static"))
        {
            macro_args::items(body, |item| {
                self.line();
                self.write(item);
            })?;
            self.line();
            return Some(());
        }
        let left = macro_args::RuleCall::read(&mut parts, source)?;
        if left.head.ends_with(b"!(") && macro_args::guarded_input(left.group) {
            return None;
        }
        self.line();
        self.rule_call(&left)?;
        let mut rest = Stack::<macro_args::RuleCall<'_>, 2>::new();
        let mut width = self.column();
        let mut operator = &[][..];
        while let Some(Element::Token(Kind::Punct(b'|' | b'&'), first)) =
            parts.next_if(|e| matches!(e, Element::Token(Kind::Punct(b'|' | b'&'), _)))
        {
            let Element::Token(Kind::Punct(_), last) = parts.next()? else {
                return None;
            };
            let op = &source[first.start..last.end];
            if !matches!(op, b"||" | b"&&") || !operator.is_empty() && operator != op {
                return None;
            }
            operator = op;
            let right = macro_args::RuleCall::read(&mut parts, source)?;
            width += 4 + right.width();
            rest.push(right);
        }
        let semicolon = matches!(parts.peek(), Some(Element::Token(Kind::Punct(b';'), _)));
        for right in rest.iter() {
            if width + usize::from(semicolon) > lim.max {
                self.line();
                self.bytes.spaces((self.depth + 1) * 4);
            } else {
                self.space();
            }
            self.write(operator);
            self.space();
            self.rule_call(right)?;
        }
        while let Some(Element::Token(Kind::Punct(b';'), separator)) =
            parts.next_if(|e| matches!(e, Element::Token(Kind::Punct(b';'), _)))
        {
            self.write(b";");
            if matches!(parts.peek(), Some(Element::Token(Kind::Punct(b'}'), _))) {
                break;
            }
            // A line break must not split joint punctuation such as `;$`.
            if !matches!(parts.peek(), Some(Element::Token(Kind::Punct(_), r)) if r.start == separator.end) {
                self.line();
            }
            self.rule_call(&macro_args::RuleCall::read(&mut parts, source)?)?;
        }
        if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b'}'), _))) {
            return None;
        }
        self.line();
        Some(())
    }

    /// A one-row definition can contain a block of statements or items in each arm.
    fn rule_block(&self, body: SyntaxNode<'_>) -> Option<Vec<u8>> {
        let lim = self.lim;
        macro_input::expansion(body, self.edition, |input| {
            let block = input.starts_with(b"{{") && input.ends_with(b"}}");
            let code = if block { &input[1..input.len() - 1] } else { input };
            let tree = rsc_syntax::parse_expression(code, self.edition);
            // Rustfmt keeps the rule when a nested macro uses its own argument grammar.
            // Check both expression and item macros. A braced macro keeps its body.
            if tree.diagnostics().iter().any(|d| d.rejects_parse())
                || tree.root().descendants().any(|node| {
                    matches!(node.kind(), NodeKind::Expression | NodeKind::Item)
                        && node.child_nodes().any(|n| {
                            n.kind() == NodeKind::TokenTree
                                && n.text().starts_with(b"(")
                                && n.parse_expression().is_none()
                        })
                })
            {
                return None;
            }
            let options = self.options;
            let output = layout(
                &tree,
                options,
                self.depth,
                Vec::new(),
                Input::Observed,
                Directives::default(),
            )
            .ok()?;
            let text = output.trim_ascii();
            if !text.contains(&b'\n') || overflow(lim, &output, 0) != 0 {
                return None;
            }
            if block {
                Some([b"{", text, b"}"].concat())
            } else {
                Some(text.to_vec())
            }
        })
    }

    /// Only rewrite a complete list of braced expansions. A matcher always keeps its source tokens.
    fn rules(&mut self, item: SyntaxNode<'_>, start: usize, source: &[u8]) -> Option<()> {
        let lim = self.lim;
        let group = item.children().find_map(|child| match child {
            Element::Node(n) if n.kind() == NodeKind::TokenTree && n.text().starts_with(b"{") => Some(n),
            _ => None,
        })?;
        if group.range().end != item.range().end {
            return None;
        }
        let header = &source[start..group.range().start];
        if let Some(declaration) = header.strip_prefix(b"macro ") {
            let signature = declaration.trim_ascii();
            if signature.starts_with(b"r#") || signature.contains(&b'/') || !signature.ends_with(b")") {
                return None;
            }
            self.write(b"macro ");
            self.write(signature);
            self.write(b" {");
            self.depth += 1;
            self.simple_expansion(group)?;
            self.depth -= 1;
            self.write(b"}");
            return Some(());
        }
        let header = header.strip_prefix(b"macro_rules")?;
        let name = header.trim_ascii_start().strip_prefix(b"!")?.trim_ascii();
        if name.contains(&b'/') {
            return None;
        }
        self.write(b"macro_rules! ");
        self.write(name);
        self.write(b" {");
        if group.text()[1..group.text().len() - 1].trim_ascii().is_empty() {
            self.write(b"}");
            return Some(());
        }
        if single_block_comment(lim, group).is_some() {
            self.space();
            self.write(group.text()[1..group.text().len() - 1].trim_ascii());
            self.write(b" }");
            return Some(());
        }
        let one_row = !group.text().contains(&b'\n');
        let mut first = true;
        let mut arms = group
            .children()
            .skip(1)
            .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)))
            .peekable();
        while let Some(part) = arms.next() {
            let initial = core::mem::take(&mut first);
            if let Element::Token(Kind::LineComment(Doc::None), r) = part {
                if !initial || source[group.range().start..r.start].contains(&b'\n') {
                    self.line();
                    if !initial && blank_line(&source[source[..r.start].trim_ascii_end().len()..r.start]) {
                        self.raw(b"\n");
                    }
                    self.bytes.spaces((self.depth + 1) * 4);
                } else {
                    self.space();
                }
                self.write(&source[r]);
                continue;
            }
            if matches!(part, Element::Token(Kind::Punct(b'}'), _)) {
                self.line();
                self.write(b"}");
                return Some(());
            }
            let [
                Some(Element::Node(matcher)),
                Some(Element::Token(Kind::Punct(b'='), eq)),
                Some(Element::Token(Kind::Punct(b'>'), gt)),
                Some(Element::Node(body)),
            ] = [Some(part), arms.next(), arms.next(), arms.next()]
            else {
                return None;
            };
            let close: &[u8] = match arms.peek()? {
                Element::Token(Kind::Punct(b';'), _) => {
                    arms.next();
                    b"};"
                }
                Element::Token(Kind::Punct(b'}'), _) => b"}",
                _ => return None,
            };
            if eq.end != gt.start || !body.text().starts_with(b"{") || matcher.text().contains(&b'\n') {
                return None;
            }
            self.line();
            let before = &source[..matcher.range().start];
            if !initial && blank_line(&before[before.trim_ascii_end().len()..]) {
                self.raw(b"\n");
            }
            self.depth += 1;
            self.write(matcher.text());
            self.write(b" => {");
            if one_row && let Some(output) = self.rule_block(body) {
                self.raw(&output[1..output.len() - 1]);
            } else {
                self.depth += 1;
                self.rule_expansion(body, source)?;
                self.depth -= 1;
            }
            self.write(close);
            self.depth -= 1;
        }
        None
    }

    fn attribute(&mut self, node: SyntaxNode<'_>, comma: bool, free: bool) {
        let lim = self.lim;
        if !crate::attributes::write_meta(lim, node, self.column(), self.style, comma, free, |text| {
            if text.starts_with(b"/*")
                && text.contains(&b'\n')
                && let Ok(comment) = core::str::from_utf8(text)
            {
                self.block_comment(comment, self.column(), false);
            } else {
                self.write(text);
            }
        }) {
            self.write(node.text());
        }
    }

    fn space(&mut self) {
        if !self.at_start() && self.bytes.last() != Some(&b' ') {
            self.bytes.push(b' ');
        }
    }

    /// List offsets count bytes. Fit the rest of the row in display columns.
    fn printed_width(&self, offset: usize) -> usize {
        let text = &self.bytes[self.start..];
        text.get(offset..).map_or(0, chains::row_width)
    }

    /// Inspect each run once. Stop at a blank line, a separate comment or an item without a comment.
    fn align_comments(&mut self, children: Children<'_>, first: &Part<'_>, source: &[u8]) {
        let lim = self.lim;
        let mut rest = children.filter(|e| !matches!(e, Element::Token(Kind::Whitespace | Kind::Punct(b','), _)));
        let mut end = first.range.end;
        let current = self.printed_width(0)
            + usize::from(
                matches!(first.role, Role::Comment(Kind::BlockComment(_))) && self.bytes.last() != Some(&b','),
            );
        let mut column = current + 1;
        // The list supplies its own indent only after the first element.
        let prefix = if matches!(
            self.bytes[..self.start].trim_ascii_end().last(),
            Some(b'(' | b'[' | b'{')
        ) {
            current.saturating_sub(self.depth * 4)
        } else {
            current
        };
        let reserved = prefix + chains::row_width(first.text);
        let mut fixed = false;
        while let Some(element) = rest.next() {
            let (start, prefix, value) = match element {
                Element::Node(pattern) if pattern.kind() == NodeKind::Pattern => {
                    let Some((prefix, value)) = arm_value(lim, pattern, &mut rest) else {
                        break;
                    };
                    (pattern.range().start, prefix, value)
                }
                Element::Node(n) if !own_row(n) => (n.range().start, 0, n),
                Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, name) => {
                    let (Some(Element::Token(Kind::Punct(b':'), _)), Some(Element::Node(n))) =
                        (rest.next(), rest.next())
                    else {
                        break;
                    };
                    (name.start, name.len() + 2, n)
                }
                _ => break,
            };
            let Some(Element::Token(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None), range)) = rest.next()
            else {
                break;
            };
            if blank_line(&source[end..start])
                || source[value.range().end..range.start].contains(&b'\n')
                    && (value.kind() != NodeKind::Parameter || source[value.range().end..range.start].contains(&b','))
                || source[range.clone()].contains(&b'\n')
            {
                break;
            }
            let empty = value.kind() == NodeKind::Block && value.text()[1..].trim_ascii_start() == b"}";
            if value.kind() == NodeKind::Block && !empty && chains::block_tail(value).is_none() {
                break;
            }
            end = range.end;
            if fixed {
                continue;
            }
            let Some(width) = (if matches!(value.kind(), NodeKind::Field | NodeKind::Parameter) {
                type_width::field(lim, value).map(usize::from)
            } else if empty {
                Some(2)
            } else if value.kind() == NodeKind::Block {
                chains::block_tail(value).and_then(|a0| chains::operand_width(lim, a0))
            } else {
                chains::operand_width(lim, value)
            }) else {
                fixed = true;
                continue;
            };
            fixed = reserved + prefix + width > lim.max;
            if !fixed {
                column = column.max(self.depth * 4 + prefix + width + 2 - usize::from(empty));
            }
        }
        if end > first.range.end {
            self.comments = (end, column);
        }
    }

    fn packed_separator(&mut self, width: usize) {
        let lim = self.lim;
        if !self.at_start() {
            // The nested list reserves one column for a comma before measuring each space and item.
            if self.printed_width(0) + width + 2 > lim.max - 1 {
                self.line();
            } else {
                self.space();
            }
        }
    }

    // Only a type continuation changes the base depth for its arguments. Alignment spaces do not.
    fn type_line(&mut self, indent: usize) {
        self.line();
        self.type_depth = indent / 4;
        self.bytes.spaces(indent);
    }

    fn line(&mut self) {
        self.type_depth = 0;
        if !self.at_start() {
            self.bytes.push(b'\n');
            self.start = self.bytes.len();
        }
    }

    fn end_line(&mut self, trailing_comment: bool) {
        if !trailing_comment {
            self.line();
        }
    }

    fn write(&mut self, text: &[u8]) {
        if self.at_start() {
            self.bytes.spaces(self.depth * 4);
        }
        self.raw(text);
    }

    fn raw(&mut self, text: &[u8]) {
        self.bytes.extend_from_slice(text);
        if let Some(last) = text.iter().rposition(|&b| b == b'\n') {
            self.start = self.bytes.len() - (text.len() - last - 1);
        }
    }

    fn arm_comments(&mut self, text: &[u8], line: bool) {
        let lim = self.lim;
        let body = &text[1..text.len() - 1];
        let comments = body.trim_ascii();
        self.space();
        // Rustfmt keeps the source when a block comment and a line comment share the only row.
        if line && comments.starts_with(b"/*") {
            self.write(text);
            return;
        }
        self.write(b"{");
        let fits = !line && self.column() + comments.len() + 3 <= lim.max;
        if !fits && body[..body.len() - body.trim_ascii_start().len()].contains(&b'\n') {
            self.line();
            self.bytes.spaces((self.depth + 1) * 4);
        } else {
            self.space();
        }
        self.write(comments);
        if fits {
            self.space();
        } else {
            self.line();
        }
        self.write(b"}");
    }

    fn macro_closure(&mut self, group: SyntaxNode<'_>, source: &[u8], options: Options) -> bool {
        let text = group.text();
        if !text.starts_with(b"(") || !text.contains(&b'|') || !text.contains(&b'\n') {
            return false;
        }
        let Some(tree) = group.parse_expression() else {
            return false;
        };
        if !chains::grouped_operand(tree.root()).is_some_and(chains::is_closure) {
            return false;
        }
        let directives = self.directives.clone();
        let Ok(output) = layout(&tree, options, self.depth, Vec::new(), Input::Observed, directives) else {
            return false;
        };
        let argument = output.trim_ascii();
        match macro_input::compare(group, source, argument, self.edition) {
            macro_input::Edit::Keep => self.write(argument),
            macro_input::Edit::Spacing(bytes) => self.write(&bytes),
            macro_input::Edit::Original => return false,
        }
        true
    }

    /// Lay out a one-row macro group as the arguments of a function call or as an array, when each element is an expression.
    /// The group can also break after each line comment.
    /// A prefix of `!` puts the callee at its column and reserves the closing punctuation. Tokens and joint punctuation stay.
    /// A gap that only `stringify!` shows can change, because Rust documents that output as unstable.
    fn macro_call(
        &self,
        group: SyntaxNode<'_>,
        source: &[u8],
        closing: usize,
        in_place: bool,
        room: Option<usize>,
    ) -> Option<Vec<u8>> {
        let lim = self.lim;
        let text = group.text();
        let path = source[..group.range().start].strip_suffix(b"!")?;
        let path = &path[path
            .iter()
            .rposition(|&b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b':'))
            .map_or(0, |at| at + 1)..];
        let column = self.printed_width(0).max(self.depth * 4);
        let measured = chains::token_width(text);
        let width = measured.unwrap_or(text.len());
        // Rustfmt can break a group that fits when its arguments pass the call width of 60 columns. A group in the
        // sole argument of a nested call must also fit the width that the call leaves.
        let fits =
            !text.contains(&b'\n') && column + width + closing <= lim.max && room.is_none_or(|room| width <= room);
        // A group gets the spacing of a call, even across its source rows, only when one of its gaps differs from that spacing.
        // Style 2021 keeps a single multiline chain beside the opening parenthesis, which the argument writer gives.
        let untidy = macro_input::untidy(group)
            && !(self.style == crate::StyleEdition::E2021
                && text.contains(&b'\n')
                && macro_args::MethodChain::plain(group));
        // Even a short group can contain an attribute or a record with more than 18 columns between its brace spaces.
        if text.starts_with(b"{")
            || fits
                && (measured.is_none()
                    || width <= lim.call + 2
                        && !untidy
                        && !text.contains(&b'#')
                        && !group
                            .descendants()
                            .any(|n| n.text().starts_with(b"{") && n.text().len() > lim.record + 4))
        {
            return None;
        }
        // A group keeps source rows that rustfmt can have written. Other rows get the layout of a call.
        let aligned = !untidy && macro_args::source_rows(group) && macro_args::indented_rows(group);
        if aligned && self.style == crate::StyleEdition::E2021 && macro_args::MethodChain::plain(group) {
            return None;
        }
        // Rustfmt can move a value to the next row if only the indentation prevents a fit.
        let before = self.bytes[self.start..]
            .strip_suffix(b"!")?
            .strip_suffix(path)?
            .trim_ascii();
        // A prefix operator such as `&` can stand between `=` and the macro.
        let operand = &before[..before.iter().rposition(|b| !b"&*!-".contains(b)).map_or(0, |at| at + 1)];
        let prefix = before.len() - operand.len();
        let value =
            !self.beside && operand.ends_with(b" =") && !operand.ends_with(b"= =") || operand.ends_with(b"return");
        let sole = in_place && before.strip_suffix(b"&").unwrap_or(before).ends_with(b"(");
        // A method on its own row can rejoin the receiver. Let the array choose its rows at the final column.
        if fits && sole && before.starts_with(b".") && text.starts_with(b"[") {
            return None;
        }
        if value
            && !fits
            && !text.contains(&b'\n')
            && (self.depth + 1) * 4 + prefix + path.len() + 1 + width + closing <= lim.max
            && !macro_args::MethodChain::breaks(lim, group, width)
        {
            return None;
        }
        // Style 2021 keeps parentheses and packed arrays on one row inside a macro.
        // A surrounding call limits its sole argument to 60 columns.
        if fits
            && !sole
            && self.style == crate::StyleEdition::E2021
            && let grouped = text[1..text.len() - 1].trim_ascii()
            && matches!(grouped.first(), Some(b'(' | b'['))
            && group.child_nodes().any(|n| {
                n.text() == grouped
                    && (grouped[0] == b'(' || macro_args::Shape::read(lim, n).is_some_and(|s| s.short_values))
            })
        {
            return None;
        }
        // Only vec! uses the array repetition syntax for its two arguments.
        if path != b"vec" && macro_args::repetition(group) {
            return None;
        }
        // A single method chain in style 2024 needs the callee width even between brackets.
        let bracket_call =
            self.style == crate::StyleEdition::E2024 && text.starts_with(b"[") && macro_args::MethodChain::plain(group);
        let callee = if text.starts_with(b"(") || bracket_call {
            path.len() + 1
        } else {
            0
        };
        let pad = (column + closing).checked_sub(self.depth * 4 + callee)?;
        let mut call = Vec::with_capacity(pad + callee + text.len());
        call.resize(pad, b'!');
        if callee != 0 {
            call.extend_from_slice(path);
            call.push(b'_');
        }
        let (arguments, sigils) = macro_input::sigils(text, self.edition);
        if bracket_call {
            call.push(b'(');
            call.extend_from_slice(&arguments[1..arguments.len() - 1]);
            call.push(b')');
        } else {
            call.extend_from_slice(&arguments);
        }
        let tree = rsc_syntax::parse_expression(&call, self.edition);
        let start = room.is_none().then_some(self.depth * 4);
        if tree.diagnostics().iter().any(|d| d.rejects_parse())
            || aligned && chains::possible_rows(lim, tree.root(), self.style, start)
        {
            return None;
        }
        let (input, directives) = (Input::MacroCall(room), self.directives.clone());
        let output = layout(&tree, self.options, self.depth, Vec::new(), input, directives).ok()?;
        let layout = macro_input::restore_sigils(output.trim_ascii().get(pad + callee..)?, &sigils, self.edition);
        // A vertical argument reserves a comma. A trailing comment can extend beyond the margin.
        // A guarded macro keeps its own spelling but can still move to a separate argument row.
        if fits && !untidy && !layout.contains(&b'\n')
            || overflow(lim, &layout, column) != 0
                && !macro_args::guarded_call(group, source)
                && !fits_before_comments(lim, &layout, column, self.edition)
        {
            return None;
        }
        let mut argument = macro_input::source_commas(group, &layout, self.edition);
        if bracket_call {
            *argument.first_mut()? = b'[';
            *argument.last_mut()? = b']';
        }
        // A short group keeps its source rather than a gap between joint and spaced punctuation, as in `a +-b`.
        match macro_input::compare(group, source, &argument, self.edition) {
            macro_input::Edit::Keep => Some(argument),
            macro_input::Edit::Spacing(bytes) if !untidy => Some(bytes),
            _ => None,
        }
    }

    /// Return whether the continuation rows fit at the new indentation.
    /// Whether this row starts at another column than the source row that holds the byte `at`.
    fn moved(&self, source: &[u8], at: usize) -> bool {
        let indent = |row: &[u8]| row.len() - row.trim_ascii_start().len();
        let row = source[..at].iter().rposition(|&b| b == b'\n').map_or(0, |end| end + 1);
        indent(&source[row..at]) != indent(&self.bytes[self.start..])
    }

    /// Write a macro group with its rows at the current indentation. Keep the source when a row then passes the limit.
    fn indented_or_kept(&mut self, node: SyntaxNode<'_>) {
        let (start, line) = (self.bytes.len(), self.start);
        if !self.indented_macro(node) {
            self.bytes.truncate(start);
            self.start = line;
            self.write(node.text());
        }
    }

    fn indented_macro(&mut self, node: SyntaxNode<'_>) -> bool {
        let lim = self.lim;
        let text = node.text();
        if text.starts_with(b"{") && text[1..text.len() - 1].trim_ascii().is_empty() {
            self.write(b"{}");
            return true;
        }
        if !text.contains(&b'\n') {
            self.write(text);
            return true;
        }
        let common = macro_args::rows(node).skip(1).filter_map(|row| row.indent).min();
        let Some(common) = common else {
            self.write(text);
            return true;
        };
        let mut fits = true;
        let mut rows = macro_args::rows(node);
        self.write(rows.next().expect("opening delimiter").text);
        for row in rows {
            self.raw(b"\n");
            // Measure the block shift even for rows whose literal spelling prevents a change.
            let mut width = (row.indent.unwrap_or(0) + row.text.len()).saturating_sub(common);
            if let Some(indent) = row.indent {
                self.bytes.spaces(self.depth * 4 + indent - common);
            }
            self.raw(row.text);
            if !row.comment.is_empty() {
                if row.text.is_empty() {
                    self.bytes.spaces((self.depth + 1) * 4);
                    width = 4;
                } else {
                    self.space();
                    width += 1;
                }
                self.raw(row.comment);
                width += row.comment.len();
            }
            fits &= self.depth * 4 + width <= lim.max || !row.text.is_ascii() || !row.comment.is_ascii();
        }
        fits
    }

    /// Align a block comment's stars or preserve the relative indentation of its prose.
    fn block_comment(&mut self, text: &str, indent: usize, inline: bool) {
        let edition = self.edition;
        let modern = self.style == crate::StyleEdition::E2024;
        let keep_first = inline && modern;
        let mut rows = text.lines();
        let first = rows.next().unwrap_or_default();
        self.write(if keep_first { first } else { first.trim_end() }.as_bytes());
        let bare = !keep_first
            && rows.any(|row| {
                let row = row.trim_start();
                !(row.starts_with('*') || row.starts_with("//") || row.starts_with("/*"))
            });
        let leading = |row: &str| {
            row.bytes()
                .take_while(|b| matches!(b, b' ' | b'\t'))
                .map(|b| if b == b'\t' { 4 } else { 1 })
                .sum::<usize>()
        };
        let body = &text.as_bytes()[2..text.len() - 2];
        let quoted = bare && modern && body.contains(&b'"');
        let rows = || {
            let mut literals = rsc_syntax::lex(body, edition)
                .filter(|t| {
                    matches!(t.kind, Kind::Literal(_)) && t.error.is_none() && body[t.range.clone()].contains(&b'\n')
                })
                .peekable();
            let mut offset = 0;
            text.split_inclusive('\n')
                .map(move |line| {
                    let start = offset;
                    offset += line.len();
                    let keep = quoted && {
                        while literals.next_if(|t| t.range.end + 2 <= start).is_some() {}
                        literals.peek().is_some_and(|t| t.range.start + 2 < start)
                    };
                    (line.trim_end_matches(['\n', '\r']), keep)
                })
                .skip(1)
        };
        let common = if bare {
            rows()
                .filter(|(row, keep)| !keep && !row.trim().is_empty())
                .map(|(row, _)| leading(row))
                .min()
                .unwrap_or(0)
        } else {
            0
        };
        for (row, keep) in rows() {
            self.raw(b"\n");
            if keep {
                self.raw(row.as_bytes());
                continue;
            }
            let content = row.trim();
            if !content.is_empty() {
                let offset = if bare {
                    leading(row).saturating_sub(common)
                } else {
                    usize::from(content.starts_with('*'))
                };
                self.bytes.spaces(indent + offset);
                self.raw(content.as_bytes());
            }
        }
    }
}

struct SourceScope<'s> {
    node: SyntaxNode<'s>,
    end: usize,
    output: usize,
    line_start: usize,
}

impl<'s> SourceScope<'s> {
    fn start(node: SyntaxNode<'s>, lines: &Lines<'_>) -> Self {
        Self {
            node,
            end: node.range().end,
            output: lines.bytes.len(),
            line_start: lines.start,
        }
    }

    /// Compare the layout with the source as `restore` would write it. Return whether the layout has fewer columns past the line limit.
    /// With `tie`, the layout also replaces the source when both stay inside the line limit.
    /// When both pass the limit by the same count, the source stays. The layout is then no proof of progress.
    fn improved(&self, lines: &Lines<'_>, tie: bool) -> bool {
        let lim = lines.lim;
        let native = &lines.bytes[self.line_start..];
        let prefix = &native[..self.output - self.line_start];
        // `restore` indents a statement that starts its line by the same amount as the layout.
        let column = if prefix.is_empty() {
            native.iter().take_while(|&&b| b == b' ').count()
        } else {
            chains::token_width(prefix).unwrap_or(prefix.len())
        };
        let (layout, source) = (overflow(lim, native, 0), overflow(lim, self.node.text(), column));
        layout < source || tie && layout == 0 && source == 0
    }

    /// After a statement kept its source for a changed token, the layout stands only if it has fewer columns past the limit.
    fn check_macro(
        self,
        lines: &mut Lines<'_>,
        source: &[u8],
        edition: Edition,
        groups: &[(Range<usize>, Vec<u8>)],
        partial: bool,
        free_derive: Option<usize>,
    ) -> bool {
        match macro_input::compare_with(self.node, source, &lines.bytes[self.output..], edition, free_derive) {
            macro_input::Edit::Keep if !partial => return false,
            macro_input::Edit::Keep => {}
            macro_input::Edit::Spacing(bytes) => {
                lines.bytes.truncate(self.output);
                lines.start = self.line_start;
                lines.raw(&bytes);
            }
            macro_input::Edit::Original => {
                self.restore(lines, groups);
                return true;
            }
        }
        if partial && !self.improved(lines, false) {
            self.restore(lines, groups);
        }
        true
    }

    fn restore(self, lines: &mut Lines<'_>, groups: &[(Range<usize>, Vec<u8>)]) {
        let ended_line = lines.at_start();
        lines.bytes.truncate(self.output);
        lines.start = self.line_start;
        // Keep the item's punctuation. Each recorded assertion passed its own token check.
        let text = self.node.text();
        let start = self.node.range().start;
        let mut from = 0;
        for (span, argument) in groups {
            lines.write(&text[from..span.start - start]);
            lines.raw(argument);
            from = span.end - start;
        }
        lines.write(&text[from..]);
        if ended_line {
            lines.line();
        }
    }
}

/// Rustfmt writes the attributes of a field, a variant or an arm on their own row, but keeps a parameter attribute inline.
fn own_row(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Attribute
        || node.kind() != NodeKind::Parameter && node.child_nodes().any(|n| n.kind() == NodeKind::Attribute)
}

/// Rustfmt aligns no trailing comment from an item with an attribute row. The next plain item starts a new group.
fn attribute_row(list: SyntaxNode<'_>, comment: usize) -> bool {
    // The comment can follow the comma of its item.
    let (mut item, mut done, mut comma, mut attribute) = (false, false, false, false);
    for element in list.children() {
        match element {
            Element::Token(_, range) if range.start >= comment => break,
            Element::Node(n) if n.range().start >= comment => break,
            Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => continue,
            Element::Token(Kind::Punct(b','), _) => (done, item) = (item, false),
            // The attributes of the list owner end at its opening delimiter.
            Element::Token(Kind::Punct(b'{' | b'(' | b'['), _) => item = false,
            // An arm attribute is a sibling of its pattern.
            Element::Node(n) if n.kind() == NodeKind::Pattern => item = attribute,
            Element::Node(n) => item |= own_row(n),
            Element::Token(..) => {}
        }
        comma = matches!(element, Element::Token(Kind::Punct(b','), _));
        attribute = matches!(element, Element::Node(n) if n.kind() == NodeKind::Attribute);
    }
    if comma { done } else { item }
}

fn blank_line(gap: &[u8]) -> bool {
    gap.split_inclusive(|&b| b == b'\n')
        .skip(1)
        .any(|row| row.ends_with(b"\n") && row.trim_ascii_start().is_empty())
}

/// Why a statement can keep its source.
#[derive(Clone, Copy, Default)]
struct Retain {
    // Rustfmt returns the statement unchanged, or it has a layout that the formatter does not derive.
    // The layout replaces the source only if it has fewer columns past the line limit.
    set: bool,
    // A detector without a reviewed layout marked the statement. An equal count then keeps the source.
    source: bool,
}

impl core::ops::BitOrAssign<bool> for Retain {
    fn bitor_assign(&mut self, mark: bool) {
        self.set |= mark;
        self.source |= mark;
    }
}

impl Retain {
    /// Rustfmt returns the statement unchanged, and the layout of this detector is complete.
    /// The layout also replaces the source when both stay inside the line limit.
    fn layout(&mut self) {
        self.set = true;
    }
}

struct Statement<'s> {
    scope: SourceScope<'s>,
    depth: usize,
    retain: Retain,
    // The pinned rustfmt suite returns this item unchanged. The source always returns.
    keep: bool,
    wrapped_pattern: bool,
    // The source end of the chain that is the statement or its bound value, and the start of its first output row.
    chain: Option<(usize, usize)>,
}

#[derive(Default)]
struct Statements<'s> {
    current: Option<Statement<'s>>,
    enclosing: Stack<Statement<'s>, 2>,
    method: Option<(usize, usize)>,
    // A statement in an attributed item kept its source because its layout changed a token.
    tokens: bool,
}

impl<'s> Statements<'s> {
    fn start(&mut self, node: Option<(SyntaxNode<'s>, Body)>, lines: &Lines<'_>) {
        let lim = lines.lim;
        // A condition in a callback can keep its original lines without restoring the entire method.
        if let Some((node, body)) = node
            && (self.method.is_none()
                || lines.at_start()
                    && node.kind() == NodeKind::Statement
                    && node.child_nodes().any(|n| n.kind() == NodeKind::Binary))
        {
            let indent = (lines.depth + 1) * 4;
            let overflows = |indent| {
                node.child_nodes()
                    .any(|ty| ty.kind() == NodeKind::Type && type_width::type_overflows(lim, ty, indent, 0))
            };
            // A method that cannot fit must never restore an entire implementation. Rustfmt keeps an alias whose
            // type cannot fit (`typenum`).
            if body == Body::Impl && !overflows(indent) || body == Body::TypeAlias && !overflows(indent - 4) {
                return;
            }
            let statement = Statement {
                scope: SourceScope::start(node, lines),
                depth: lines.depth,
                retain: Retain::default(),
                keep: matches!(body, Body::Impl | Body::TypeAlias)
                    || node.kind() == NodeKind::Item && type_width::default_overflows(lim, node, indent),
                wrapped_pattern: false,
                chain: None,
            };
            if let Some(previous) = self.current.replace(statement) {
                self.enclosing.push(previous);
            }
        }
    }

    fn chain_suffix(&self, chained: bool, lines: &Lines<'_>) -> usize {
        usize::from(
            chained
                && self
                    .current
                    .as_ref()
                    .is_some_and(|s| s.scope.line_start == lines.start && s.scope.node.text().ends_with(b";")),
        )
    }

    fn method(&mut self, end: usize, lines: &Lines<'_>) {
        if self.current.is_some() {
            self.method.get_or_insert((end, lines.start));
        }
    }

    fn check_literal(
        &mut self,
        lim: crate::Limits,
        text: &[u8],
        lists: &Lists,
        depth: usize,
        style: crate::StyleEdition,
        receiver: bool,
    ) {
        let Some(list) = lists.last() else { return };
        let Some(statement) = self.current.as_mut() else { return };
        let mut rows = text.split(|&b| b == b'\n');
        let Some(first) = rows.next() else { return };
        // A method checks the remaining rows of both its receiver and its arguments.
        if text.len() > lim.max
            && (self.method.is_some()
                || !text.starts_with(b"r") && (receiver || !chains::continued_string(text, style)))
            && lists.iter().any(|l| l.kind.call())
            && let Some(last) = rows.next_back()
            && (chains::token_width(last).is_some_and(|w| w + usize::from(!receiver && list.vertical()) > lim.max)
                || rows.any(|row| row.len() > lim.max && chains::token_width(row).is_some_and(|w| w > lim.max)))
        {
            statement.retain |= true;
        }
        // Reserve a comma on the argument row. Style 2024 permits an overlong escaped string.
        let indent = (depth + usize::from(!list.vertical())) * 4;
        if indent + first.len() < lim.max || chains::token_width(first).is_none_or(|w| indent + w < lim.max) {
            return;
        }
        if first.len() == text.len() {
            statement.retain |= style == crate::StyleEdition::E2021
                && text.starts_with(b"\"")
                && self.method.is_none()
                && (list.kind.call()
                    || matches!(list.kind, ListKind::Tuple { .. }) && lists.iter().any(|l| l.kind.call()));
        } else if list.vertical() && (text.starts_with(b"\"") || text.starts_with(b"b\"")) {
            statement.retain |= style == crate::StyleEdition::E2021 || !first.ends_with(b"\\");
        }
    }

    fn finish(
        &mut self,
        next: usize,
        lines: &mut Lines<'_>,
        source: &[u8],
        observed: Option<Range<usize>>,
        free_derive: Option<usize>,
        mut trial: Option<&mut Trial>,
    ) -> Option<Range<usize>> {
        let (lim, edition) = (lines.lim, lines.edition);
        // Rustfmt rejects a chain with a code row past the limit (`wrap_str`). The rows of its receiver count.
        let method = self.method.take_if(|(end, _)| *end <= next);
        if let Some(statement) = self.current.as_mut() {
            let chain = statement.chain.take_if(|(end, _)| *end <= next);
            for (_, start) in method.into_iter().chain(chain) {
                statement.retain |= lines
                    .bytes
                    .get(start..)
                    .is_some_and(|rows| code_row_past(lim, rows, edition));
            }
        }
        let mut restored = None;
        while self.current.as_ref().is_some_and(|s| s.scope.end <= next)
            && let Some(Statement {
                scope, retain, keep, ..
            }) = core::mem::replace(&mut self.current, self.enclosing.pop())
        {
            // A procedural macro can read each token of an attributed item. A statement that changes one keeps its source.
            let tokens = observed
                .as_ref()
                .is_some_and(|r| r.start <= scope.node.range().start && scope.end <= r.end)
                && matches!(
                    macro_input::compare_with(scope.node, source, &lines.bytes[scope.output..], edition, free_derive),
                    macro_input::Edit::Original
                );
            if let Some(trial) = trial.as_deref_mut().filter(|trial| trial.level <= TRIALS) {
                let rows = lines.bytes[scope.line_start..].trim_ascii_end();
                let past = code_rows_past(lim, rows, edition);
                if scope.node.range().start == trial.statement {
                    // Style 2021 rejects a string past the limit. A statement inside this one keeps its own rows.
                    trial.failed = retain.set && (past != 0 || rows.contains(&b'\n'))
                        || lines.style == crate::StyleEdition::E2021 && past > trial.nested;
                    continue;
                }
                if let Some(outer) = &self.current
                    && outer.scope.node.range().start == trial.statement
                {
                    trial.nested += past;
                }
            }
            if !(retain.set || keep || tokens) {
                continue;
            }
            if self.method.is_some()
                && let Some(parent) = self.current.as_mut()
                && scope
                    .node
                    .text()
                    .split(|&b| b == b'\n')
                    .skip(1)
                    .any(|row| row.len() > lim.max && chains::token_width(row).is_some_and(|w| w > lim.max))
            {
                parent.retain |= true;
            }
            // Only a statement that keeps its source for a token alone makes the item compare both layouts.
            let retained = keep || retain.set && !scope.improved(lines, !retain.source);
            if retained || tokens {
                self.tokens |= !retained;
                restored = Some(scope.node.range());
                scope.restore(lines, &[]);
            }
        }
        restored
    }
}

/// Whether a row past the line limit ends in code or in a string. Rustfmt rejects a chain with such a row
/// (`wrap_str`). It skips a row that ends in a comment (`filter_normal_code`).
fn code_row_past(lim: crate::Limits, output: &[u8], edition: Edition) -> bool {
    code_rows_past(lim, output, edition) != 0
}

fn code_rows_past(lim: crate::Limits, output: &[u8], edition: Edition) -> usize {
    let past = |row: &[u8]| row.len() > lim.max && chains::token_width(row).is_some_and(|w| w > lim.max);
    if !output.split(|&b| b == b'\n').any(past) {
        return 0;
    }
    let (mut row, mut comment, mut count) = (0, false, 0);
    for token in rsc_syntax::lex(output, edition) {
        let ends_comment = match token.kind {
            Kind::Whitespace => comment,
            Kind::BlockComment(_) => true,
            _ => false,
        };
        for at in token.range.clone().filter(|&at| output[at] == b'\n') {
            count += usize::from(!ends_comment && past(&output[row..at]));
            row = at + 1;
            comment = false;
        }
        if token.kind != Kind::Whitespace {
            comment = matches!(token.kind, Kind::LineComment(_) | Kind::BlockComment(_));
        }
    }
    count + usize::from(!comment && past(&output[row..]))
}

/// Count the columns past the line limit in all rows. The first row starts at the given column.
fn overflow(lim: crate::Limits, text: &[u8], column: usize) -> usize {
    let mut rows = text.split(|&b| b == b'\n');
    let first = rows
        .next()
        .map_or(0, |row| column + chains::token_width(row).unwrap_or(row.len()));
    rows.filter(|row| row.len() > lim.max)
        .map(|row| chains::token_width(row).unwrap_or(row.len()))
        .fold(first.saturating_sub(lim.max), |sum, width| {
            sum + width.saturating_sub(lim.max)
        })
}

/// Check the code up to each line comment. A pair of slashes in a literal is part of the code.
fn fits_before_comments(lim: crate::Limits, text: &[u8], mut column: usize, edition: Edition) -> bool {
    let mut start = 0;
    for token in rsc_syntax::lex(text, edition) {
        if matches!(token.kind, Kind::LineComment(_)) {
            if overflow(lim, text[start..token.range.start].trim_ascii_end(), column) != 0 {
                return false;
            }
            start = token.range.end;
            column = 0;
        }
    }
    start != 0 && overflow(lim, &text[start..], column) == 0
}

/// Only a sole function or macro call inherits the element width.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Elements {
    Multiple,
    Calls(u8),
    Callback(u8),
    Range(u8),
    Single,
    Call { tries: u8 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CastLayout {
    Normal,
    Split(u8),
    Reused,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Arguments {
        packed: bool,
        match_block: bool,
    },
    SingleArgument {
        call_tries: Option<u8>,
        combine_chain: bool,
        binary: bool,
        split_method: Option<bool>,
        cast: CastLayout,
    },
    Tuple {
        elements: Elements,
        packed: bool,
    },
    ClosureArgument(Option<chains::ClosureHead>),
    Record,
    Variant,
    Parameters {
        where_clause: bool,
        suffix: u8,
        flat: u8,
        result: Option<u8>,
        variadic: bool,
    },
    TupleFields {
        width: u8,
    },
    Generics {
        width: u8,
        owner: GenericOwner,
    },
    Array {
        elements: Elements,
        packed: bool,
    },
    Repeat,
    Types(type_width::Group),
}

impl ListKind {
    fn singleton(self) -> bool {
        matches!(
            self,
            Self::Array {
                elements: Elements::Single | Elements::Range(_),
                ..
            } | Self::Tuple {
                elements: Elements::Single,
                ..
            }
        )
    }

    fn call(self) -> bool {
        matches!(
            self,
            Self::Arguments { .. } | Self::SingleArgument { .. } | Self::ClosureArgument(_)
        )
    }

    fn tuple_callback(self) -> bool {
        matches!(
            self,
            Self::Tuple {
                elements: Elements::Callback(_),
                ..
            }
        )
    }

    fn packed(self) -> bool {
        matches!(
            self,
            Self::Array { packed: true, .. } | Self::Tuple { packed: true, .. } | Self::Arguments { packed: true, .. }
        )
    }

    fn closer(self) -> u8 {
        match self {
            Self::Record | Self::Variant => b'}',
            Self::Generics { .. } => b'>',
            Self::TupleFields { .. } => b')',
            Self::Types(group) => group.close,
            Self::Array { .. } | Self::Repeat => b']',
            Self::Arguments { .. }
            | Self::SingleArgument { .. }
            | Self::ClosureArgument(_)
            | Self::Tuple { .. }
            | Self::Parameters { .. } => b')',
        }
    }
}

/// Return the end of the opening brace when the fields need separate lines.
pub(super) fn record_open(lim: crate::Limits, mut value: SyntaxNode<'_>) -> Option<usize> {
    while value.kind() == NodeKind::Prefix {
        let Element::Node(inner) = value.children().last()? else {
            return None;
        };
        value = inner;
    }
    if value.kind() != NodeKind::Aggregate {
        return None;
    }
    value.children().find_map(|c| match c {
        Element::Token(Kind::Punct(b'{'), r) if wide_fields(lim, value, r.end) => Some(r.end),
        _ => None,
    })
}

/// These tokens alone can exceed the inline record limit.
pub(super) fn wide_fields(lim: crate::Limits, node: SyntaxNode<'_>, start: usize) -> bool {
    fields_overflow(lim, node, start, true)
}

/// A record can pack its rest pattern beside the last field after its parent has split.
pub(super) fn multiline_record_pattern(lim: crate::Limits, pattern: SyntaxNode<'_>) -> bool {
    pattern.text().contains(&b'{')
        && pattern
            .tokens()
            .any(|(k, r)| k == Kind::Punct(b'{') && fields_overflow(lim, pattern, r.end, false))
}

// A field pattern includes the indentation of each field and the closing brace.
// A newline replaces a space. The final field takes a comma unless it is the rest pattern.
fn record_pattern_width(lim: crate::Limits, pattern: SyntaxNode<'_>, indent: usize) -> usize {
    let width = usize::from(type_width::flat(lim, pattern, pattern.range().start).unwrap_or(lim.over));
    let mut fields = 0;
    let mut previous = None;
    let mut rest = false;
    let mut nested = 0;
    for (kind, range) in pattern.tokens().filter(|(k, _)| *k != Kind::Whitespace) {
        match kind {
            Kind::Punct(b'{') if fields == 0 => {
                if !fields_overflow(lim, pattern, range.end, false) {
                    return width;
                }
                // Short fields and the rest pattern can share one row.
                if !wide_fields(lim, pattern, range.end) {
                    return width + indent * 2 + 4;
                }
                fields = 1;
            }
            _ if fields == 0 => continue,
            Kind::Punct(b'{' | b'(' | b'[') => nested += 1,
            Kind::Punct(b'}') if nested == 0 => {
                fields -= usize::from(previous == Some(Kind::Punct(b',')));
                return width + fields * (indent + 4) + indent + usize::from(!rest);
            }
            Kind::Punct(b'}' | b')' | b']') => nested -= 1,
            Kind::Punct(b',') if nested == 0 => fields += 1,
            Kind::Punct(b'.') if nested == 0 && previous == Some(Kind::Punct(b'.')) => rest = true,
            _ => {}
        }
        previous = Some(kind);
    }
    width
}

fn fields_overflow(lim: crate::Limits, node: SyntaxNode<'_>, start: usize, pack_rest: bool) -> bool {
    let mut minimum = 0;
    let mut nested = 0;
    let mut comma = false;
    let mut note = false;
    let mut multiple = false;
    for (token, range) in node.tokens().filter(|(_, r)| r.start >= start) {
        match token {
            Kind::Whitespace => continue,
            Kind::Punct(b'}') if nested == 0 => break,
            Kind::Punct(b'.')
                if nested == 0
                    && comma
                    && pack_rest
                    && node.kind() == NodeKind::Pattern
                    && node.text()[range.start - node.range().start..].starts_with(b"..") =>
            {
                break;
            }
            Kind::Punct(b'{' | b'(' | b'[') => nested += 1,
            Kind::Punct(b'}' | b')' | b']') => nested -= 1,
            Kind::BlockComment(Doc::None) if nested == 0 && node.kind() == NodeKind::Aggregate => {
                minimum += range.len() + 2;
                note = true;
            }
            Kind::Punct(b':') if nested == 0 => {
                // Only a field separator needs a space. A path separator keeps both colons together.
                let at = range.start - node.range().start;
                minimum += usize::from(node.text()[at - 1] != b':' && node.text().get(at + 1) != Some(&b':'));
            }
            _ => {}
        }
        multiple |= comma && nested == 0;
        minimum += usize::from(comma) * 2;
        comma = token == Kind::Punct(b',');
        if !comma && !matches!(token, Kind::LineComment(_) | Kind::BlockComment(_)) {
            minimum += range.len();
        }
        // Reserve one indentation level around a comment in a list of fields.
        if minimum + 4 * usize::from(note && multiple) > lim.record {
            return true;
        }
    }
    false
}

pub(super) fn block_argument(lim: crate::Limits, mut value: SyntaxNode<'_>) -> bool {
    if chains::is_if(value) && short_if_width(lim, value).is_none()
        || value.kind() == NodeKind::Binary
            && value.text().contains(&b'{')
            && value
                .descendants()
                .any(|n| chains::is_if(n) && short_if_width(lim, n).is_none())
    {
        return true;
    }
    value = chains::argument_value(value);
    // A call or tuple that contains a multiline tuple needs its own line in the enclosing list.
    if matches!(value.kind(), NodeKind::Postfix | NodeKind::Aggregate)
        && value.children().any(|c| {
            matches!(c, Element::Node(n)
            if n.kind() == NodeKind::Aggregate && chains::multiline_tuple(lim, n))
        })
    {
        return true;
    }
    matches!(
        value.kind(),
        NodeKind::Aggregate | NodeKind::Postfix | NodeKind::Expression
    ) && value.text().contains(&b'{')
        && !chains::is_closure(value)
        && value.descendants().any(|n| {
            n.kind() == NodeKind::Aggregate && record_open(lim, n).is_some()
                || n.kind() == NodeKind::Expression
                    && n.text().starts_with(b"match")
                    && n.children().any(|c| matches!(c, Element::Token(Kind::Punct(b'='), _)))
        })
}

/// Each line comment needs a row. A separate block comment after an attribute also keeps its row.
fn tuple_fields(lim: crate::Limits, children: Children<'_>, source: &[u8]) -> (u8, bool) {
    let mut fields = 0;
    let mut commented = false;
    let mut width = 0usize;
    let mut separator = None;
    for child in children {
        match child {
            Element::Token(Kind::Punct(b')'), _) => break,
            Element::Token(Kind::Punct(b','), r) => separator = Some(r.end),
            Element::Token(Kind::LineComment(_), _) => return (0, true),
            Element::Token(Kind::BlockComment(_), r) => {
                if source[r.clone()].contains(&b'\n')
                    || separator.is_some_and(|end| source[end..r.start].contains(&b'\n'))
                {
                    return (0, true);
                }
                // The list budget reserves six bytes for each inline comment.
                commented = true;
                width += r.len() + 6;
            }
            Element::Node(f) if f.kind() == NodeKind::Field => {
                separator = None;
                if f.text().contains(&b'/') {
                    let mut attribute = None;
                    for part in f.children() {
                        match part {
                            Element::Node(a) if a.kind() == NodeKind::Attribute => attribute = Some(a.range().end),
                            Element::Token(Kind::LineComment(_), _) => return (0, true),
                            Element::Token(Kind::BlockComment(_), r)
                                if attribute.is_some_and(|end| source[end..r.start].contains(&b'\n')) =>
                            {
                                return (0, true);
                            }
                            _ => {}
                        }
                    }
                }
                width += type_width::field(lim, f).map_or(0, usize::from) + usize::from(fields != 0) * 2;
                fields += 1;
            }
            _ => {}
        }
    }
    (
        chains::line_width(width),
        width > lim.call && (fields > 1 || fields == 1 && commented) || width > lim.max,
    )
}

/// Only a final comment group can move in front of the closing parenthesis.
/// A comma after the group belongs to the argument. A blank line ends the group.
fn trailing_call_comment(children: Children<'_>, mut end: usize, source: &[u8]) -> bool {
    let mut comma = false;
    for child in children {
        match child {
            Element::Token(Kind::Whitespace, _) => {}
            Element::Token(Kind::Punct(b')'), _) => return true,
            Element::Token(Kind::Punct(b','), _) if !comma => comma = true,
            Element::Token(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None), r)
                if !comma && source[end..r.start].contains(&b'\n') && !blank_line(&source[end..r.start]) =>
            {
                end = r.end
            }
            _ => return false,
        }
    }
    false
}

/// Measure the next short element. Rustfmt reserves six extra columns for an attached comment.
fn packed_width(lim: crate::Limits, children: &Children<'_>, source: &[u8]) -> Option<usize> {
    let mut rest = children
        .clone()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace | Kind::Punct(b','), _)));
    let mut leading = None;
    let value = loop {
        match rest.next()? {
            Element::Node(value) => break value,
            Element::Token(Kind::LineComment(_), range) => {
                leading.get_or_insert(range.start..range.end).end = range.end;
            }
            _ => return None,
        }
    };
    let width = if value.kind() == NodeKind::Literal && value.text().contains(&b'\n') {
        value.text().len()
    } else {
        chains::operand_width(lim, value)?
    } + leading.map_or(0, |r| r.len() + 6);
    Some(match rest.next() {
        Some(Element::Token(Kind::LineComment(_), range))
            if !source[value.range().end..range.start].contains(&b'\n') =>
        {
            width + range.len() + 6
        }
        _ => width,
    })
}

/// Include the pattern, optional guard and arrow in the width of a match arm.
fn arm_value<'s>(
    lim: crate::Limits,
    pattern: SyntaxNode<'s>,
    rest: &mut impl Iterator<Item = Element<'s>>,
) -> Option<(usize, SyntaxNode<'s>)> {
    let mut width = type_width::flat(lim, pattern, pattern.range().start)
        .map(usize::from)
        .or_else(|| chains::operand_width(lim, pattern))?
        + b" => ".len();
    let mut arrow = rest.next()?;
    if matches!(arrow, Element::Token(Kind::Keyword, _)) {
        let Element::Node(guard) = rest.next()? else {
            return None;
        };
        width += b" if ".len() + chains::guard_width(lim, guard)?;
        arrow = rest.next()?;
    }
    let (Element::Token(Kind::Punct(b'='), _), Element::Token(Kind::Punct(b'>'), _), Element::Node(value)) =
        (arrow, rest.next()?, rest.next()?)
    else {
        return None;
    };
    Some((width, value))
}

/// Moving the match adds four columns to each arm. Count the comma on a flat arm.
pub(super) fn arm_breaks_below(lim: crate::Limits, value: SyntaxNode<'_>, indent: usize) -> bool {
    let mut rest = value
        .children()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace | Kind::Punct(b','), _)));
    while let Some(element) = rest.next() {
        if let Element::Node(pattern) = element
            && pattern.kind() == NodeKind::Pattern
            && let Some((prefix, tail)) = arm_value(lim, pattern, &mut rest)
            && let Some(width) = chains::operand_width(lim, chains::block_tail(tail).unwrap_or(tail))
            && (lim.max - 3..=lim.max).contains(&(indent + prefix + width + 1))
        {
            return true;
        }
    }
    false
}

/// Adjacent trailing comments align by element width, even when a row holds several elements.
/// Inspect each group once, at its first comment.
fn comment_width(lim: crate::Limits, children: &Children<'_>, source: &[u8], mut width: usize) -> usize {
    let mut rest = children
        .clone()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace | Kind::Punct(b','), _)))
        .skip(1)
        .peekable();
    while let Some(Element::Node(value)) = rest.next()
        && let Some(Element::Token(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None), range)) = rest.next()
        && !matches!(
            rest.peek(),
            Some(Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _))
        )
        && (!source[value.range().end..range.start].contains(&b'\n')
            || matches!(rest.peek(), Some(Element::Token(Kind::Punct(b')'), _)))
                && !source[value.range().end..range.start].contains(&b','))
        && let Some(next) = chains::operand_width(lim, value)
    {
        width = width.max(next);
    }
    width
}

/// The argument is a chain on a block of more than one row. Rustfmt keeps a chain off the row of its call when the
/// chain cannot take one row (`force_one_line_chain`).
fn block_chain(lim: crate::Limits, value: SyntaxNode<'_>, style: crate::StyleEdition) -> bool {
    let mut root = value;
    while root.kind() == NodeKind::Postfix
        && let Some(Element::Node(receiver)) = root.children().next()
    {
        root = receiver;
    }
    root.range() != value.range() && chains::multiline_block(lim, root, style).is_some()
}

/// The argument is a macro call, or a method chain that starts at one. Rustfmt lets neither overflow after another
/// argument.
fn macro_root(mut value: SyntaxNode<'_>) -> bool {
    while let Some(receiver) = value.method_receiver() {
        value = receiver;
    }
    macro_args::call_group(value).is_some()
}

/// Short literals with a combined flat width above 60 always occupy packed rows.
fn packed_literals(lim: crate::Limits, array: SyntaxNode<'_>) -> bool {
    if array.kind() != NodeKind::Aggregate || array.range().len() <= 40 {
        return false;
    }
    let mut width = 0usize;
    for child in array.children() {
        match child {
            Element::Node(n)
                if n.kind() == NodeKind::Literal
                    && matches!(n.single_token(), Some(Kind::Literal(_)))
                    && chains::short_argument(lim, n)
                    && !n.text().contains(&b'\n') =>
            {
                width = width.saturating_add(chains::row_width(n.text()) + 2);
            }
            Element::Token(Kind::Punct(b'[' | b']' | b',') | Kind::Whitespace, _) => {}
            _ => return false,
        }
    }
    width.saturating_sub(2) > lim.call
}

#[derive(Clone, Copy)]
enum CallFit {
    Default,
    Arguments(u8),
    ClosureList(u8),
    MatchList(chains::ClosureList),
    FlatCallback { full: u8, header: u8 },
    ClosureCall(chains::ClosureCall),
    Conditional(chains::ConditionalClosure),
    Block(chains::BlockArgument),
    Control(u8),
    Record(u8, u8),
    RecordCallback(u8),
    Range(u8),
    OpaqueGroup,
    LiteralReceiver(u8),
    Receiver { head: u8, full: Option<u8> },
    Method(chains::LastMethod),
    CallbackMethod(u8, u8),
    Packed(chains::MethodHeaders),
    PlainMethod(chains::PlainMethod),
    Closure(u8, chains::ClosureHead),
    Match(u8, chains::ClosureHead),
    NestedMatch(u8, u8, chains::ClosureHead),
    NestedFunction(u8, u8, u8),
}

fn list_open<'s>(
    lim: crate::Limits,
    mut kind: ListKind,
    node: SyntaxNode<'s>,
    start: usize,
    style: crate::StyleEdition,
    first_argument: &mut Option<chains::Shape<'s>>,
) -> Role<'s> {
    if kind == ListKind::Record && wide_fields(lim, node, start) {
        return Role::ListOpen(kind, true);
    }
    let mut line_comment = false;
    let mut literal_row = None;
    let mut multiline_binary = false;
    let mut nested_call = false;
    let mut opaque_group = false;
    let mut nested_chain = false;
    let mut nested_list = false;
    let mut prior_block = None;
    let mut arguments = 0;
    let mut short_elements = true;
    let mut wide_record = false;
    let mut call_tries = None;
    let mut field = false;
    let mut wide_receiver = false;
    let mut fit = CallFit::Default;
    let mut last = None;
    let mut closure = None;
    for child in node.children() {
        if let Element::Node(value) = child
            && matches!(
                kind,
                ListKind::Arguments { .. } | ListKind::Array { .. } | ListKind::Tuple { .. }
            )
            && value.range().start >= start
        {
            // A postfix expression can start with an attribute on its receiver. A chain that keeps the rows of its
            // source takes rows of its own: rustfmt cannot put it on the row of the call (`force_one_line_chain`).
            if value.kind() == NodeKind::Attribute
                || value.text().starts_with(b"#")
                || value.text().contains(&b'\n') && chains::commented_method(value)
                || kind.call() && block_chain(lim, value, style)
            {
                return Role::ListOpen(kind, true);
            }
            arguments += 1;
            last = Some(value);
            if kind.call()
                && matches!(
                    value.kind(),
                    NodeKind::Prefix | NodeKind::Expression | NodeKind::Postfix
                )
                && value.text().contains(&b'\n')
                && (value.kind() == NodeKind::Prefix
                    || value.kind() == NodeKind::Postfix
                        && arguments > 1
                        && !chains::method_call(value)
                        && !value.child_nodes().any(chains::is_closure)
                    || macro_root(value))
                && value.tokens().any(|(k, r)| {
                    matches!(k, Kind::Literal(_))
                        && node.text()[r.start - node.range().start..r.end - node.range().start].contains(&b'\n')
                })
            {
                nested_call = true;
                // A slice of a multiline literal follows the same first-row limit as the literal.
                if value.kind() == NodeKind::Prefix
                    && let slice = chains::chain_operand(value)
                    && slice.kind() == NodeKind::Postfix
                    && slice.text().ends_with(b"]")
                    && matches!(slice.children().next(), Some(Element::Node(n)) if n.kind() == NodeKind::Literal)
                {
                    literal_row = value.text().iter().position(|&b| b == b'\n');
                }
            }
            if value.kind() == NodeKind::Literal && literal_row.is_none() {
                literal_row = value.text().iter().position(|&b| b == b'\n');
            }
            multiline_binary |= value.kind() == NodeKind::Binary
                && (value.text().contains(&b'\n') && binary::commented_operator(value)
                    || binary::right_operand(value).is_some_and(binary::multiline_match));
            if arguments == 1 && matches!(kind, ListKind::Array { .. }) && value.range().len() > lim.call - 2 {
                wide_record = chains::record_start(lim, value).is_some_and(|head| head > lim.call);
            }
            short_elements = short_elements && chains::short_argument(lim, value);
            let callback = chains::chain_operand(value);
            if chains::is_closure(callback) {
                closure = Some(callback);
            }
            if arguments == 1 && kind.call() {
                field = value.kind() == NodeKind::Postfix
                    && value
                        .child_nodes()
                        .any(|n| n.kind() == NodeKind::Operator && n.text() == b".");
                call_tries = chains::element_call(value);
            }
            nested_call |= prior_block.is_some()
                || chains::multiline_tuple(lim, value)
                || value.kind() == NodeKind::Aggregate
                    && value.text().starts_with(b"[")
                    && (value.text().contains(&b'/') || value.text().contains(&b'#'))
                    && value.children().any(|child| match child {
                        Element::Token(token, _) => matches!(token, Kind::LineComment(_)),
                        // The parser attaches documentation to the element as an attribute.
                        Element::Node(n) => n.kind() == NodeKind::Attribute || n.text().starts_with(b"#"),
                    });
            prior_block = chains::multiline_block(lim, value, style);
            // A final block shares only its header with the preceding arguments. An argument with a line comment
            // takes more than one row, and only a closure or a block can then share the row of the call.
            nested_call = nested_call
                || prior_block.is_none()
                    && (block_argument(lim, value)
                        || kind.call()
                            && !chains::is_closure(chains::chain_operand(value))
                            && (value.text().contains(&b'/')
                                && value.tokens().any(|(k, _)| matches!(k, Kind::LineComment(_)))
                                // An `if` past the width of a one-row conditional takes rows wherever it stands.
                                || value.text().contains(&b'{')
                                    && value
                                        .descendants()
                                        .any(|n| chains::is_if(n) && short_if_width(lim, n).is_none())));
            nested_list |= matches!(
                value.kind(),
                NodeKind::Aggregate
                    | NodeKind::Postfix
                    | NodeKind::Expression
                    | NodeKind::Prefix
                    | NodeKind::Block
                    | NodeKind::Range
                    | NodeKind::Binary
            ) || value.kind() == NodeKind::Path
                && value
                    .child_nodes()
                    .any(|n| matches!(n.kind(), NodeKind::Type | NodeKind::Generics));
            nested_call |=
                (kind.call() || matches!(kind, ListKind::Tuple { .. })) && binary::has_wide_record(lim, value);
            let operand = chains::chain_operand(value);
            if !nested_call && operand.kind() == NodeKind::Postfix && operand.text().contains(&b'{') {
                nested_call = operand
                    .children()
                    .any(|c| matches!(c, Element::Node(n) if chains::multiline_block(lim, n, style).is_some()));
            }
            // A chain that keeps its source has no rows to choose.
            if operand.kind() == NodeKind::Postfix
                && (operand.text().len() > 30 || operand.text().contains(&b'\n') || operand.text().contains(&b'/'))
                && !chains::commented_method(operand)
            {
                if arguments == 1
                    && kind.call()
                    && let Some((open, head)) = chains::method_closure(lim, operand)
                {
                    fit = CallFit::Closure(open, head);
                }
                if let Some(shape) = chains::Shape::read(lim, operand) {
                    let split = shape.receiver_wraps(lim);
                    let first_call = arguments == 1 && kind.call();
                    let record = first_call.then(|| shape.record_receiver(lim)).flatten();
                    if let Some(width) = record {
                        fit = CallFit::Receiver {
                            head: width,
                            full: None,
                        };
                        wide_receiver = true;
                        nested_chain = true;
                    } else if arguments == 1
                        && !split
                        && (shape.receiver > lim.call || first_call && shape.wide_receiver_call(lim))
                    {
                        wide_receiver = shape.receiver > lim.call;
                        if first_call && !matches!(fit, CallFit::Closure(..)) {
                            let full = shape.block_receiver_width();
                            if full.is_some() || shape.receiver_call() {
                                fit = CallFit::Receiver {
                                    head: chains::line_width(shape.receiver),
                                    full,
                                };
                            }
                        }
                    }
                    if first_call && !split && record.is_none() {
                        if let Some(block) = shape.block_method(lim) {
                            fit = CallFit::Block(block);
                        } else if let Some(width) = shape.literal_row() {
                            fit = CallFit::LiteralReceiver(width);
                        } else if let Some(condition) = shape.conditional_closure(lim, operand, style) {
                            fit = CallFit::Conditional(condition);
                        } else if let Some((open, head)) = shape.match_closure(lim, operand) {
                            fit = CallFit::Match(open, head);
                        } else if let Some((prefix, open, head)) = shape.nested_match(lim, operand) {
                            fit = CallFit::NestedMatch(prefix, open, head);
                        } else if let Some((prefix, full, closers)) = shape.nested_function(lim, operand) {
                            fit = CallFit::NestedFunction(prefix, full, closers);
                        } else if let Some(headers) = shape.packed {
                            fit = CallFit::Packed(headers);
                        } else if let Some(method) = shape.argument_method(lim) {
                            fit = CallFit::Method(method);
                        } else if let Some((header, method)) = shape.callback_method(lim) {
                            fit = CallFit::CallbackMethod(header, method);
                        } else if let Some(call) = shape.closure_call() {
                            fit = CallFit::ClosureCall(call);
                        } else if (!chains::method_call(node) || chains::short_callee(node) && shape.receiver_call())
                            && let Some(method) = shape.plain_method(lim, value, chains::short_callee(node))
                        {
                            fit = CallFit::PlainMethod(method);
                        }
                    }
                    nested_chain |= split || shape.wraps(lim, 0) || shape.argument_chain;
                    if arguments == 1 {
                        *first_argument = Some(shape);
                    }
                }
                nested_call |= chains::multiline_call(lim, operand);
            } else if operand.kind() == NodeKind::Expression
                && (value.text().len() > 30 || value.text().contains(&b'\n'))
                && let Some(group) = macro_args::call_group(operand)
            {
                if let Some(shape) = macro_args::Shape::measure(lim, group) {
                    // A multiline argument must split the caller before a horizontal list removes its last comma.
                    nested_call |=
                        shape.wraps_arguments || group.range().start - value.range().start + shape.width > lim.call;
                } else {
                    // A line comment still needs a break when the argument reader cannot measure the group.
                    nested_call |= !group.text().starts_with(b"{")
                        && group.text().contains(&b'\n')
                        && group
                            .children()
                            .any(|part| matches!(part, Element::Token(Kind::LineComment(_), _)));
                    opaque_group |= macro_args::block_group(group)
                        || (matches!(kind, ListKind::Tuple { .. }) || group.text().starts_with(b"{"))
                            && group.text().contains(&b'\n');
                }
            }
        }
        if let Element::Token(token, range) = child
            && range.start >= start
        {
            match token {
                Kind::Punct(b) if b == kind.closer() => break,
                Kind::LineComment(Doc::None) => {
                    line_comment |= !matches!(kind, ListKind::Parameters { flat: 0, .. })
                        || !node.text()[range.end - node.range().start..]
                            .trim_ascii_start()
                            .starts_with(b")");
                }
                Kind::BlockComment(Doc::None) if let ListKind::Parameters { flat, .. } = &mut kind => {
                    let text = &node.text()[range.start - node.range().start..range.end - node.range().start];
                    // The list budget reserves six columns around each inline comment.
                    *flat = chains::line_width(
                        usize::from(*flat)
                            + if text.contains(&b'\n') {
                                lim.max + 1
                            } else {
                                text.len() + 6
                            },
                    );
                }
                Kind::BlockComment(Doc::None)
                    if kind.call() || matches!(kind, ListKind::Array { .. } | ListKind::Tuple { .. }) =>
                {
                    let (before, after) = node.text().split_at(range.start - node.range().start);
                    let code = before.trim_ascii_end();
                    if code.ends_with(b",") {
                        // A comment on its own row, or one that ends the row of its item, takes a vertical list.
                        line_comment |= before[code.len()..].contains(&b'\n')
                            || after[range.len()..].iter().find(|b| !matches!(b, b' ' | b'\t' | b'\r')) == Some(&b'\n');
                        // The final note shares the packed row. Count the same padding as for parameters.
                        if kind.call()
                            && short_elements
                            && arguments > 1
                            && node.text()[range.end - node.range().start..].trim_ascii() == b")"
                        {
                            let mut width = range.len() + 6 + 2 * (arguments - 1);
                            for part in node.children() {
                                if let Element::Node(arg) = part
                                    && arg.range().start >= start
                                {
                                    width += chains::operand_width(lim, arg).unwrap_or(0);
                                }
                            }
                            line_comment |= width > lim.call;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let short_callee = kind.call() && arguments == 1 && closure.is_none() && chains::short_callee(node);
    // A short caller can share the start of the receiver even before a field or `.await`.
    let discard_fit = match fit {
        CallFit::Receiver { .. } => !short_callee,
        _ => field,
    };
    if line_comment || discard_fit {
        fit = CallFit::Default;
    }
    let short_callee = short_callee && !wide_receiver;
    let closure_list = if arguments > 1 && closure.is_some() {
        chains::closure_arguments(lim, node, start)
    } else {
        None
    };
    let mut kind = if matches!(kind, ListKind::Array { .. } | ListKind::Tuple { .. }) {
        let elements = match last {
            Some(value) if arguments == 1 => {
                if matches!(kind, ListKind::Array { .. })
                    && value.kind() == NodeKind::Range
                    && let Some(width) = chains::operand_width(lim, value)
                {
                    Elements::Range(chains::line_width(width))
                // A cast can use the entire row before its left operand needs to split.
                } else if value.kind() != NodeKind::Binary
                    && let Some(tries) = chains::element_call(value)
                {
                    Elements::Call { tries }
                } else {
                    Elements::Single
                }
            }
            _ if matches!(kind, ListKind::Tuple { .. })
                && let Some(width) = closure_list.and_then(|list| list.tuple_header(lim)) =>
            {
                Elements::Callback(width)
            }
            _ => Elements::Multiple,
        };
        if matches!(kind, ListKind::Array { .. }) {
            ListKind::Array {
                elements,
                packed: short_elements,
            }
        } else {
            ListKind::Tuple {
                elements,
                packed: short_elements,
            }
        }
    } else if kind.call()
        && arguments == 1
        && let Some(value) = closure
    {
        ListKind::ClosureArgument(chains::closure_head(lim, value))
    } else if kind.call() && arguments == 1 {
        ListKind::SingleArgument {
            call_tries,
            split_method: None,
            binary: last.is_some_and(|arg| arg.kind() == NodeKind::Binary),
            cast: CastLayout::Normal,
            // A short caller can share the receiver line only if the chain breaks before a dot.
            combine_chain: short_callee && !field && (nested_chain || !matches!(fit, CallFit::Closure(..))),
        }
    } else if kind.call() {
        ListKind::Arguments {
            packed: short_elements,
            match_block: false,
        }
    } else {
        kind
    };
    // Check long, simple calls before writing the first argument. Short lists can defer to the closing delimiter.
    let list_bytes = node.range().end - start;
    let measure_list = arguments > 1
        && !short_elements
        && nested_list
        && list_bytes > 20
        && closure_list.as_ref().is_none_or(|list| list.first.is_none());
    let nested_width = measure_list
        .then(|| chains::arguments_width(lim, node, start))
        .flatten();
    if let ListKind::Array {
        packed: false,
        elements,
    }
    | ListKind::Tuple {
        packed: false,
        elements,
    } = &mut kind
        && let Some(width) = nested_width
        && node.child_nodes().any(|n| n.kind() == NodeKind::Postfix)
    {
        *elements = Elements::Calls(chains::line_width(width));
    }
    // Only the first row of a multiline argument can share the opening delimiter.
    let vertical = line_comment
        || kind.call() && closure.is_some_and(|a0| split_record_parameter(lim, a0))
        || literal_row.is_some_and(|width| {
            width > lim.call || arguments > 1 || !(short_callee || matches!(kind, ListKind::Array { .. }))
        })
        || multiline_binary && !short_callee
        || arguments == 1 && wide_record
        // A final const block can share the opening line only with a short callee.
        || prior_block == Some(chains::BlockPrefix::Const) && kind.call() && !short_callee
        || arguments > 1 && opaque_group && !kind.call()
        // A tuple can span rows without splitting its elements when the final callback supplies the break.
        || matches!(kind, ListKind::Tuple { packed: false, .. }) && !kind.tuple_callback() && chains::multiline_tuple(lim, node)
        || arguments > 1 && chains::holds_multi_row_item(lim, node, start)
        || arguments > 1
            && matches!(kind, ListKind::Array { .. })
            && chains::final_block_row(lim, node).is_some_and(|row| row > lim.call)
        || closure_list.as_ref().is_some_and(|args| usize::from(args.match_block.unwrap_or(args.required)) > lim.call)
        || nested_chain && !short_callee
            && !matches!(kind, ListKind::Array { elements: Elements::Single, .. })
            && !(arguments == 1 && matches!(fit, CallFit::Closure(..) | CallFit::Match(..)))
        || arguments > 1
            && !short_elements
            && (nested_call
                || if nested_list {
                    chains::contains_block_closure(lim, node, start)
                        || measure_list && nested_width.is_none()
                            && matches!(kind, ListKind::Array { .. } | ListKind::Tuple { .. })
                            && last.is_some_and(|tail| node.tokens().take_while(|(_, r)| r.start < tail.range().start)
                                .any(|(k, _)| matches!(k, Kind::LineComment(_))))
                        || measure_list
                            && (nested_width.is_some_and(|width| width > lim.call) || chains::long_argument_list(lim, node))
                } else {
                    kind.call() && list_bytes > lim.call && chains::long_argument_list(lim, node)
                });
    if kind.call() && arguments != 0 {
        if arguments > 1 && opaque_group {
            fit = CallFit::OpaqueGroup;
        } else if let Some(args) = closure_list.as_ref().filter(|list| list.first.is_some()) {
            fit = if args.match_block.is_some() {
                CallFit::MatchList(*args)
            } else {
                CallFit::ClosureList(args.required)
            };
        } else if closure_list
            .as_ref()
            .is_some_and(|list| list.call_tail && !chains::method_call(node))
            && let Some((_, header)) = chains::callback_row(lim, node)
        {
            // A free call overflows its final callback only when the row fits through the opening brace.
            fit = CallFit::ClosureList(chains::line_width(header));
        } else if let Some(args) = closure_list
            .as_ref()
            .filter(|list| list.call_tail && chains::method_call(node))
            && let Some((_, width)) = chains::callback_row(lim, node)
        {
            let header = chains::line_width(width);
            fit = if arguments == 2 || node.method_receiver().is_some_and(|r| r.kind() == NodeKind::Path) {
                CallFit::ClosureList(header)
            } else {
                CallFit::FlatCallback {
                    full: args.required,
                    header,
                }
            };
        } else if let Some(arg) = last.filter(|&n| arguments > 1 && chains::is_closure(n))
            && let Some(body) = chains::closure_tail(arg)
            && matches!(body.kind(), NodeKind::Path | NodeKind::Literal)
            && let Some(tail) = chains::operand_width(lim, body)
            // A multiline receiver can prevent a flat measurement of the full expression.
            && let Some(width) = chains::arguments_width(lim, node, start).or_else(|| {
                closure_list.map(|list| usize::from(list.required))
            })
        {
            // A short body can move inside braces. Only the header must share the first line.
            fit = CallFit::ClosureList(chains::line_width(
                width.saturating_sub(tail) + 1 + chains::closure_reserve(arg),
            ));
        } else if arguments == 1
            && let Some(width) = last.and_then(|a0| chains::control_argument_width(lim, a0))
        {
            fit = CallFit::Control(chains::line_width(width));
        } else if arguments == 1
            && let Some((head, flat)) = last.and_then(|a0| chains::record_argument(lim, a0))
        {
            fit = CallFit::Record(head, flat);
        } else if arguments == 1
            && let Some(width) = last
                .filter(|&n| {
                    chains::range_argument(n)
                        && (!short_callee
                            || n.kind() != NodeKind::Range
                            || matches!(n.children().next(), Some(Element::Node(left))
                        if chains::operand_width(lim, left).is_some_and(|width| width > lim.call && width < lim.max)))
                })
                .and_then(|a0| chains::operand_width(lim, a0))
        {
            fit = CallFit::Range(if last.is_some_and(|a0| binary::range_wraps(lim, a0)) {
                lim.over
            } else {
                chains::line_width(width)
            });
        } else if arguments == 1
            && !short_callee
            && !line_comment
            && let Some(width) = last.and_then(|a0| chains::record_callback_width(lim, a0))
        {
            fit = CallFit::RecordCallback(width);
        } else if matches!(fit, CallFit::Default)
            && let Some(block) = last.and_then(|arg| chains::BlockArgument::read(lim, node, start, arg, arguments == 1))
        {
            fit = CallFit::Block(block);
        } else if !vertical
            && closure.is_none()
            && let Some(width) = nested_width
        {
            fit = CallFit::Arguments(chains::line_width(width));
        }
        Role::CallOpen(kind, vertical, node, fit)
    } else {
        Role::ListOpen(kind, vertical)
    }
}

/// Resolve a list at its actual opening column before the renderer emits its first element.
struct ListStart {
    kind: ListKind,
    split_closure: bool,
    vertical: bool,
    argument_width: u8,
    omit_comma: bool,
}

impl ListStart {
    fn fit_call(
        &mut self,
        (call, fit): (SyntaxNode<'_>, CallFit),
        lines: &Lines<'_>,
        lists: &Lists,
        statements: &mut Statements<'_>,
        source: &[u8],
        arm_semicolon: bool,
    ) {
        let lim = lines.lim;
        let end = call.range().end;
        let single = chains::sole_argument(call);
        let method = chains::method_call(call) || matches!(fit, CallFit::Block(block) if block.method);
        if method {
            statements.method(end, lines);
        }
        let reserve = |suffix: &[u8]| usize::from(closing_punctuation(lim, suffix, false, lists.iter().rev()).0);
        let method_tries = || {
            if method && chains::short_receiver(call).is_none() {
                source[end..]
                    .trim_ascii_start()
                    .iter()
                    .take_while(|&&b| b == b'?')
                    .count()
            } else {
                0
            }
        };
        // A separate argument must fit its path and comma, or its callee and opening parenthesis.
        let indent = (lines.depth + 1) * 4;
        if call.range().len() + indent > lim.max - 5
            && let Some(arg) = single
            && let Some(statement) = statements.current.as_mut()
            && (arg.kind() == NodeKind::Path && type_width::path_overflows(lim, arg, indent + 1)
                || !method && chains::path_call_overflows(lim, arg, indent))
        {
            statement.retain |= true;
            return;
        }
        // A block shares its first line with both parentheses and the caller's closing punctuation.
        if single.is_some_and(|arg| arg.kind() == NodeKind::Block)
            && lines.column() + 3 + reserve(&source[end..]) > lim.max
        {
            self.vertical = true;
            return;
        }
        // Rustfmt lets a parenthesized argument overflow only after a callee of fewer than four characters.
        // Otherwise the argument needs its own row when it passes the call width of 60 columns.
        if let Some(arg) = single
            && chains::grouped_operand(arg).is_some()
            && !chains::short_callee(call)
            && chains::operand_width(lim, arg)
                .is_none_or(|width| width > lim.call || lines.column() + 2 + width + reserve(&source[end..]) > lim.max)
        {
            self.vertical = true;
            return;
        }
        // Several arguments take one row within the call width unless the last is a closure or a block, which can
        // overflow (`can_be_overflowed_expr` of rustfmt). A row that the column ends breaks an enclosing list first.
        if matches!(self.kind, ListKind::Arguments { .. })
            && !self.vertical
            && chains::fixed_arguments_width(lim, call).is_some_and(|width| width > lim.call)
        {
            self.vertical = true;
            return;
        }
        // A method argument that does not fit its row overflows on one row through its last method
        // (`force_one_line_chain` of rustfmt), and that row must fit the call width (`last_item_shape`). A callee of
        // fewer than four characters combines.
        // The overflow also yields when the last method takes one row of its own below the receiver, in the room
        // after the opening parenthesis (`format_last_child`).
        if let Some(arg) = single
            && !chains::short_callee(call)
            && let Some(head) = chains::method_head(lim, arg)
            && chains::operand_width(lim, arg)
                .is_none_or(|width| lines.column() + 2 + width + reserve(&source[end..]) > lim.max)
            && (head > lim.call
                // A macro group laid out as a call starts with `!`. Its arguments keep their overflow.
                || source.first() != Some(&b'!')
                    && chains::last_link_width(lim, arg)
                        .is_some_and(|link| lines.column() + 2 + reserve(&source[end..]) + link <= lim.max))
        {
            self.vertical = true;
            return;
        }
        // A chain that ends in a field or `.await` does not overflow either. It takes the row of its call or a row of
        // its own, where it can break. A joint `?.` in a macro group starts no row, so that argument keeps its overflow.
        if let Some(arg) = single
            && !chains::short_callee(call)
            && chains::ends_in_field(arg)
            && !(source.first() == Some(&b'!') && arg.text().windows(2).any(|pair| pair == b"?."))
            && chains::operand_width(lim, arg)
                .is_some_and(|width| lines.column() + 2 + width + reserve(&source[end..]) > lim.max)
        {
            self.vertical = true;
            return;
        }
        // A range does not overflow (`can_be_overflowed_expr`) unless the callee has fewer than four characters
        // (`combine_arg_with_callee`). A chain of an operand can take more rows.
        if let Some(arg) = single
            && arg.kind() == NodeKind::Range
            && !chains::short_callee(call)
            && (binary::range_wraps(lim, arg)
                || binary::right_operand(arg).is_some_and(|bound| {
                    chains::Shape::read(lim, chains::chain_operand(bound)).is_some_and(|chain| chain.wraps(lim, 0))
                })
                || chains::operand_width(lim, arg)
                    .is_some_and(|width| lines.column() + 2 + width + reserve(&source[end..]) > lim.max))
        {
            self.vertical = true;
            return;
        }
        // A path used as a value has to fit with the closing punctuation before its type arguments can split.
        if let Some(arg) = single
            && arg.kind() == NodeKind::Path
            && arg.text().ends_with(b">")
            && let Some(width) = chains::operand_width(lim, arg)
            && lines.column() + 2 + reserve(&source[end..]) + width > lim.max
        {
            self.vertical = true;
            let used = indent + width + 1;
            if method
                && (lim.max + 1..=lim.max + 2).contains(&used)
                && let Some(statement) = statements.current.as_mut()
            {
                statement.retain |= true;
            }
            return;
        }
        // Split the outer list before an inner call can consume the last columns of the line.
        // A method can still need more room for its try operators.
        if let CallFit::Arguments(width) = fit
            && !lists.last().is_some_and(|parent| parent.inline_arguments(lines))
        {
            self.vertical |= lines.column() + 2 + reserve(&source[end..]) + usize::from(width) > lim.max;
        }
        if let CallFit::Block(block) = fit
            && (matches!(self.kind, ListKind::Arguments { .. }) || !source[end..].trim_ascii_start().starts_with(b"."))
        {
            let used = lines.column() + 2 + reserve(&source[end..]);
            // A nested function shares the argument budget through the opening brace of its final block.
            let mut room = lim.max.saturating_sub(used);
            if !method
                && matches!(self.kind, ListKind::Arguments { .. })
                && let Some(left) = lists
                    .last()
                    .and_then(|l| l.nested_room(lim, lines.bytes.len() + 1, lines.start))
            {
                room = room.min(left.saturating_sub(1));
            }
            self.vertical |= block.vertical(lim, room, indent);
            return;
        }
        if let ListKind::ClosureArgument(Some(head)) = &mut self.kind {
            let suffix = &source[end..];
            let after_open = lines.column() + 1;
            let reserved = reserve(suffix);
            if method {
                if lines.bytes[lines.start..].trim_ascii_start().starts_with(b".") {
                    self.vertical |= head.split_conditional(lim, call, lines.column());
                    // Only the final method reserves the tries again when fitting a callback body.
                    let suffix = suffix.trim_ascii_start();
                    let tries = suffix.iter().take_while(|&&b| b == b'?').count();
                    if !suffix[tries..].trim_ascii_start().starts_with(b".") {
                        head.method_tries = chains::line_width(tries);
                    }
                }
                if head.call {
                    self.vertical |= head.split_call(lim, call, after_open, reserved + 2 * method_tries());
                }
            } else if let Some(room) = lists
                .iter()
                .rev()
                .enumerate()
                .map_while(|(depth, outer)| {
                    outer
                        .nested_room(lim, lines.bytes.len() + 1, lines.start)
                        .map(|room| room.saturating_sub(depth))
                })
                .min()
            {
                self.vertical |= head.move_nested(lim, room);
            }
            let used = after_open + 1 + reserved;
            self.vertical |= head.wide_record(lim, used);
            if head.fixed_width != 0 {
                let width = usize::from(head.fixed_width);
                self.vertical |= used + width > lim.max;
                if method
                    && self.vertical
                    && indent + width + 1 > lim.max
                    && let Some(statement) = statements.current.as_mut()
                {
                    statement.retain |= true;
                }
                return;
            }
            if head.match_width != 0 {
                let tries = method_tries();
                if lists.last().is_some_and(|list| list.split_closure) {
                    self.vertical = true;
                    head.move_match(lim, indent, 1, 0);
                } else {
                    self.vertical |= head.move_match(lim, after_open, reserved + tries * 2, tries);
                }
            }
        }
        let ListKind::SingleArgument {
            combine_chain,
            call_tries,
            split_method,
            cast,
            ..
        } = &mut self.kind
        else {
            if matches!(fit, CallFit::ClosureList(width) if usize::from(width) > lim.call)
                && chains::split_borrowed_parameters(lim, call, lines.column() + 1) == Some(true)
            {
                self.vertical = false;
                self.split_closure = true;
                return;
            }
            // A separate method can put its final callback in braces.
            let width = match fit {
                CallFit::ClosureList(width) => Some(width),
                CallFit::MatchList(args) => {
                    let block = args.match_block_at(lim, lines.column() + 1);
                    if let ListKind::Arguments { match_block, .. } = &mut self.kind {
                        *match_block = block.is_some();
                    }
                    let first = block.unwrap_or(args.required);
                    self.vertical |= usize::from(first) > lim.call;
                    Some(first)
                }
                CallFit::FlatCallback { full, header } => {
                    Some(if lines.bytes[lines.start..].trim_ascii_start().starts_with(b".") {
                        header
                    } else {
                        full
                    })
                }
                _ => None,
            };
            if !self.vertical
                && let Some(width) = width
            {
                let used = lines.column() + 2 + reserve(&source[end..]) + method_tries() * 2;
                self.vertical = used + usize::from(width) > lim.max
                    || lists
                        .last()
                        .and_then(|outer| outer.nested_room(lim, lines.bytes.len() + 1, lines.start))
                        .is_some_and(|room| usize::from(width) >= room);
                return;
            }
            // A nested method shares its last line with the closing punctuation of its callers.
            if !self.vertical && matches!(self.kind, ListKind::Arguments { packed: false, .. }) {
                let suffix = source[end..].trim_ascii_start();
                let outer = lists.last().filter(|list| !list.vertical()).map(|list| list.kind);
                let nested = matches!(outer, Some(ListKind::SingleArgument { .. }));
                // A let-else initializer has the same allowance as a binding that ends in a semicolon.
                let mut tail = suffix;
                let mut tries = 0;
                while tries < lim.max
                    && let Some(rest) = tail.strip_prefix(b"?")
                {
                    tail = rest.trim_ascii_start();
                    tries += 1;
                }
                let let_else = tail.starts_with(b"else");
                if !let_else && (!method || !nested && tries == 0) {
                    return;
                }
                // The binary expression already reserves the tries of its final operand.
                let operand =
                    tail.starts_with(b")") && matches!(outer, Some(ListKind::SingleArgument { binary: true, .. }));
                // On a separate method line, the receiver no longer reserves the tries.
                let line = lines.bytes[lines.start..].trim_ascii_start();
                let extra = if !method
                    || operand
                    || tries == 0
                    || chains::short_receiver(call)
                        .is_some_and(|name| line.strip_prefix(name).is_some_and(|rest| rest.starts_with(b".")))
                {
                    0
                } else if line.starts_with(b".") {
                    tries
                } else {
                    2 * tries
                };
                let used = lines.column() + 2 + reserve(suffix) + extra + usize::from(let_else);
                self.argument_width = chains::line_width(lim.max.saturating_sub(used).min(lim.call));
            }
            return;
        };
        if !*combine_chain
            && !self.vertical
            && !chains::short_callee(call)
            && let Some(arg) = single
            && arg.text().contains(&b'{')
            && chains::method_call(arg)
            && chains::aggregate_chain_breaks(lim, arg, indent)
        {
            self.vertical = true;
            return;
        }
        // Split the list first when an index still needs another line at the argument indent.
        if !self.vertical
            && call.range().len() > lim.max.saturating_sub(lines.column()) / 3
            && let Some(arg) = single
            && arg.text().ends_with(b"]")
            && chains::chain_operand(arg).kind() == NodeKind::Postfix
            && chains::operand_width(lim, arg).is_some_and(|width| indent + width + 1 > lim.max)
        {
            self.vertical = true;
            return;
        }
        if !self.vertical
            && !*combine_chain
            && matches!(fit, CallFit::Default)
            && !chains::short_callee(call)
            && chains::nested_chain_breaks(lim, call, Some(indent))
        {
            self.vertical = true;
            return;
        }
        if !self.vertical
            && method
            && lists.last().is_some_and(|list| {
                !list.vertical()
                    && matches!(
                        list.kind,
                        ListKind::SingleArgument {
                            combine_chain: false,
                            ..
                        }
                    )
            })
            && let Some(array) = single
            && array.kind() == NodeKind::Aggregate
            && array.text().starts_with(b"[")
            && chains::array_chain_breaks(lim, array, indent)
            && !chains::array_chain_breaks(lim, array, (lines.depth + 2) * 4)
        {
            self.vertical = true;
            return;
        }
        // The argument stays horizontal inside the delimiters, so it does not gain a comma.
        if !method
            && !self.vertical
            && let Some(tail) = lines.bytes[lines.start..].trim_ascii_start().strip_prefix(b">")
            && (tail.is_empty() || tail.starts_with(b"::"))
            && let Some(width) = single.and_then(|a0| chains::operand_width(lim, a0))
            && lines.column() + width + 1 > lines.path_room(lists, reserve(&source[end..]))
        {
            self.vertical = true;
            self.omit_comma = true;
            return;
        }
        if let CallFit::LiteralReceiver(width) = fit {
            let width = usize::from(width);
            self.vertical |= width > lim.call || lines.column() + 2 + width + reserve(&source[end..]) > lim.max;
            if indent + width >= lim.max
                && let Some(statement) = statements.current.as_mut()
            {
                statement.retain |= true;
            }
            return;
        }
        let nested_room = || Some(lines.nested_room(lists, lines.bytes.len() + 1)?.saturating_sub(1));
        // If the last method cannot fit even below its receiver, split its arguments within the outer call.
        if !method
            && matches!(fit, CallFit::Default | CallFit::PlainMethod(_))
            && let Some(room) = nested_room()
            && let Some(arg) = single
            && chains::method_continuation(lim, arg).is_some_and(|width| indent + width > lines.column() + 1 + room)
            && chains::method_head(lim, arg).is_some_and(|head| head <= room)
        {
            self.vertical = false;
            *call_tries = Some(0);
            self.argument_width = chains::line_width(room);
            *split_method = Some(false);
            return;
        }
        if !method
            && call_tries.is_none()
            && call.text().contains(&b'|')
            && let Some(room) = nested_room()
            && let Some(open) = chains::callback_method_open(lim, call)
        {
            self.vertical = open > room;
            *call_tries = Some(0);
            self.argument_width = chains::line_width(room);
            return;
        }
        // Measure the last method with the actual closing punctuation, even for chains longer than a line.
        if !*combine_chain && let CallFit::CallbackMethod(header, method) = fit {
            let suffix = 1 + reserve(&source[end..]);
            self.vertical = indent + usize::from(method) + suffix <= lim.max
                || lines.column() + 1 + usize::from(header) + suffix > lim.max;
            if !self.vertical {
                *split_method = Some(false);
            }
            return;
        }
        if self.vertical && matches!(fit, CallFit::Default) {
            let used = lines.column() + 2 + reserve(&source[end..]);
            // The intermediate method can place its argument on a line with a trailing comma.
            if !*combine_chain
                && let Some((open, inner)) = chains::nested_method_open(lim, call)
                && open <= lim.call
                && used + open <= lim.max
                && let Some(shape) = chains::Shape::read(lim, inner)
                && (shape.callback_method(lim).is_some_and(|(header, method)| {
                    indent + usize::from(header) < lim.max && indent + 4 + usize::from(method) >= lim.max
                }) || shape
                    .argument_method(lim)
                    .is_some_and(|m| m.fits_argument(lim, indent, indent + 4, 1)))
            {
                self.vertical = false;
                return;
            }
            if let Some(room) = nested_room()
                && call.text().contains(&b'|')
                && chains::split_nested_closure(lim, call, room, (lines.column() + 1 + room).saturating_sub(indent))
                    == Some(true)
            {
                self.vertical = false;
                self.split_closure = true;
            }
            return;
        }

        // The closing punctuation of a flat jump includes the semicolon we add.
        // A closure or a match arm can end this line before the statement ends.
        let suffix = &source[end..];
        let jump = statements.current.as_ref().is_some_and(|statement| {
            let scope = &statement.scope;
            scope.end <= source.len()
                && needs_semicolon(scope.node, source)
                && (scope.end == end
                    || source.get(end..scope.end).is_some_and(|tail| tail.trim_ascii() == b")")
                        && lists.last().is_some_and(|list| !list.vertical()))
        });
        let reserve = reserve(suffix)
            + usize::from(jump || arm_semicolon && suffix.iter().all(|b| b.is_ascii_whitespace() || *b == b'?'));
        let used = lines.column() + 2 + reserve;
        if method
            && !*combine_chain
            && !matches!(fit, CallFit::Receiver { .. })
            && call.range().len() > 30
            && let Some((head, tail, width)) = single.and_then(|a0| chains::wide_method(lim, a0))
            && used + width > lim.max
        {
            self.vertical = head > lim.call || used + head > lim.max || indent + tail + 1 + reserve <= lim.max;
            *split_method = (!self.vertical).then_some(false);
            return;
        }
        if method
            && !self.vertical
            && suffix.trim_ascii_start().starts_with(b"?")
            && let Some(arg) = single.map(chains::chain_operand)
            && arg.kind() == NodeKind::Aggregate
            && arg.text().starts_with(b"[")
        {
            // The method and receiver each reserve the tries before the array chooses its layout.
            *call_tries = Some(0);
            self.argument_width = chains::line_width(lim.max.saturating_sub(used + 2 * method_tries()));
            return;
        }
        if method
            && !self.vertical
            && (lines.bytes[lines.start..].trim_ascii_start().starts_with(b".")
                || lists.last().is_some_and(|l| l.vertical()))
            && let Some(arg) = single
            && let Some(left) = binary::cast_operand(arg)
            && let Some(width) = chains::operand_width(lim, arg)
            && used + width > lim.max
            && !chains::cast_head(lim, left)
                .is_some_and(|(head, broken)| broken && head <= lim.call && used + head <= lim.max)
        {
            if used + width == lim.max + 1
                && let Some(statement) = statements.current.as_mut()
            {
                statement.retain |= true;
            }
            self.vertical = true;
            self.omit_comma = chains::operand_width(lim, left).is_some_and(|w| used + w <= lim.max);
            return;
        }
        // The left operand of a cast can occupy the entire row. Only its first line counts toward the call limit.
        if !self.vertical
            && matches!(fit, CallFit::Default)
            && let Some(arg) = single
            && let Some(left) = binary::cast_operand(arg)
            && let Some((head, broken)) = chains::cast_head(lim, left)
            && let Some(full) = chains::operand_width(lim, arg)
        {
            *call_tries = None;
            let nested = chains::nested_argument(arg);
            if broken {
                self.vertical = head > lim.call || used + head > lim.max;
            } else if lines.column() + 1 + head <= lim.max
                || !nested
                || chains::free_call_head(lim, left, lim.call).is_some_and(|width| width > lim.call)
            {
                let inline = used + full <= lim.max;
                let separate = indent + full < lim.max;
                if !inline && separate && head <= lim.call {
                    // The second layout reuses the whole cast. Only its operand had to fit the first line.
                    *cast = CastLayout::Reused;
                    self.vertical = used + full > lim.max + 1;
                } else {
                    let overflow = !inline || !separate && nested;
                    let share = *combine_chain || nested || chains::method_call(left);
                    self.vertical = overflow && head > lim.call || !separate && !(overflow && share);
                    if !separate {
                        *cast = CastLayout::Split(chains::line_width(if self.vertical { 1 } else { 1 + reserve }));
                    }
                }
            }
            return;
        }
        if let CallFit::RecordCallback(width) = fit {
            self.vertical = usize::from(width) > lim.call || used + usize::from(width) > lim.max;
            if !self.vertical {
                *split_method = Some(false);
            }
            return;
        }
        if let CallFit::Control(width) = fit {
            self.vertical |= usize::from(width) > lim.call || used + usize::from(width) > lim.max;
            return;
        }
        if let CallFit::Record(width, flat) = fit {
            let width = usize::from(width);
            let room = nested_room();
            if used + usize::from(flat) <= lim.max && (method || room.is_none_or(|limit| usize::from(flat) <= limit)) {
                return;
            }
            self.vertical |= width > room.unwrap_or(lim.call) || used + width > lim.max;
            if !method
                && !self.vertical
                && let Some(room) = room
            {
                *call_tries = Some(0);
                self.argument_width = chains::line_width(room);
            }
            if self.vertical
                && indent + width >= lim.max
                && let Some(statement) = statements.current.as_mut()
            {
                statement.retain |= true;
            }
            return;
        }
        let outer_list = lists.last().is_some_and(|list| list.inline_arguments(lines));
        if let CallFit::Range(width) = fit {
            self.vertical |= !outer_list && used + usize::from(width) > lim.max;
            return;
        }
        if let CallFit::NestedFunction(prefix, full, closers) = fit {
            // A break before the inner function leaves only the method prefix on this line.
            let width = if used + usize::from(full) + usize::from(closers) <= lim.max {
                full
            } else {
                prefix
            };
            self.vertical |= usize::from(width) > lim.call || used + usize::from(width) > lim.max;
            *split_method = Some(false);
            return;
        }
        if let CallFit::NestedMatch(prefix, open, head) = fit {
            let prefix = usize::from(prefix);
            let (_, width) = head.match_placement(lim, open, lines.column() + 1 + prefix, reserve + 2);
            self.vertical |= prefix + width > lim.call || used + prefix + width > lim.max;
            return;
        }
        if let CallFit::Match(open, head) = fit {
            let (placement, _) = head.match_placement(lim, open, lines.column() + 1, reserve + 1);
            self.vertical |= !*combine_chain && placement == chains::Placement::Argument;
            let inner = if self.vertical {
                head.match_placement(lim, open, indent, 1).0
            } else {
                placement
            };
            self.split_closure = inner == chains::Placement::Block;
            *split_method = Some(inner == chains::Placement::Argument);
            return;
        }
        if let CallFit::Conditional(condition) = fit {
            let placement = condition.placement(lim, used);
            self.vertical = matches!(placement, chains::Placement::Argument | chains::Placement::Method);
            // On its own line the argument ends with a comma.
            let inner = if self.vertical {
                condition.placement(lim, indent + 1)
            } else {
                placement
            };
            self.split_closure = inner == chains::Placement::Block;
            *split_method = Some(inner == chains::Placement::Argument);
            return;
        }
        if let CallFit::PlainMethod(method) = fit {
            // The closing parenthesis of a short call sees only the first try.
            let used = if *combine_chain && suffix.trim_ascii_start().starts_with(b"?") {
                lines.column() + 3
            } else {
                used
            };
            let jump = lines.bytes[lines.start..].trim_ascii_start().starts_with(b"return ");
            let placement = method.placement(lim, used, indent, 1 + reserve + usize::from(jump), *combine_chain);
            self.vertical |= placement == chains::Placement::Argument;
            self.omit_comma = *combine_chain && used > indent && placement == chains::Placement::Argument;
            *split_method = (!self.vertical).then_some(placement == chains::Placement::Method);
            return;
        }
        // The outer constructor limits this call. A short receiver can keep the method beside it and split the body.
        if !method
            && let CallFit::ClosureCall(callback) = fit
            && callback.short_receiver
            && let Some(room) = nested_room()
        {
            let right = (lines.column() + 1 + room).min(lim.max);
            let placement = callback.placement(
                lim,
                lim.max.saturating_sub(room),
                indent,
                lim.max.saturating_sub(right),
                *combine_chain,
            );
            self.vertical = matches!(placement, chains::Placement::Argument | chains::Placement::Method);
            self.omit_comma = *combine_chain && placement != chains::Placement::Block;
            *split_method = Some(false);
            if placement == chains::Placement::Block {
                *call_tries = Some(0);
            }
            return;
        }
        // A short receiver can stay beside its method. Compare both layouts within the outer argument budget below.
        if let CallFit::ClosureCall(callback) = fit
            && (!callback.short_receiver || method || nested_room().is_none())
        {
            let placement = callback.placement(lim, used, indent, reserve + 1, *combine_chain);
            self.vertical |= placement == chains::Placement::Argument;
            // A split method still needs a comma after the argument. A flat callback can use the whole row.
            self.omit_comma = *combine_chain
                && callback.fits_argument(lim, indent)
                && matches!(placement, chains::Placement::Inline | chains::Placement::Argument);
            *combine_chain = placement == chains::Placement::Method;
            return;
        }
        if let CallFit::Packed(headers) = fit {
            self.vertical = headers.move_argument(lim, lim.max.saturating_sub(used), indent, *combine_chain);
            return;
        }
        if self.vertical
            && let CallFit::Method(method) = fit
        {
            self.vertical = !method.fits_argument(lim, lines.column() + 1, indent, 1 + reserve)
                || method.cast_fills_line(lim, call, indent);
            return;
        }
        if !self.vertical
            && let CallFit::Closure(open, head) = fit
        {
            let used = nested_room().map_or(used, |room| used.max(lim.max.saturating_sub(room)));
            let middle = chains::nested_method_open(lim, call);
            let placement = head.placement(lim, open, used + usize::from(middle.is_some()));
            self.vertical = !*combine_chain && placement == chains::Placement::Argument;
            if let Some((first, inner)) = middle {
                // The intermediate call reserves its own closing parenthesis.
                let room = lim.max.saturating_sub(used);
                if usize::from(open) + 1 > room
                    && first <= room.min(lim.call)
                    && !chains::Shape::read(lim, inner).is_some_and(|s| s.split_at(lim, indent, indent + 4, 1))
                {
                    self.vertical = false;
                }
                if !self.vertical {
                    *call_tries = Some(0);
                    self.argument_width = chains::line_width(room);
                }
            }
            self.split_closure = placement == chains::Placement::Block;
            return;
        }
        // A receiver that breaks inside its own call can share a short callee's line.
        if let CallFit::Receiver { head, full } = fit {
            let jump = lines.bytes[lines.start..].trim_ascii_start().starts_with(b"return ");
            if used + usize::from(head) + usize::from(jump) > lim.max {
                self.vertical = false;
                *call_tries = Some(0);
                *combine_chain = true;
            } else if let Some(width) = full {
                self.vertical = used + usize::from(width) > lim.max;
            }
        }
        if self.vertical || outer_list {
            return;
        }

        // The closing parenthesis sees only the first try. Reserve the full suffix before writing the argument.
        if reserve > 1
            && suffix.trim_ascii_start().starts_with(b"?")
            && (lists.last().is_none_or(List::vertical)
                || suffix.iter().copied().find(|b| !b.is_ascii_whitespace() && *b != b'?') == Some(b';'))
            && call.range().len() > lim.max.saturating_sub(used) / 3
            && chains::single_argument_overflows(
                lim,
                call,
                lim.max.saturating_sub(
                    used + usize::from(lines.bytes[lines.start..].trim_ascii_start().starts_with(b"return ")),
                ),
            )
        {
            self.vertical = true;
            return;
        }
        let short_statement = *combine_chain
            && method
            && suffix.trim_ascii_start().starts_with(b";")
            && statements
                .current
                .as_ref()
                .is_some_and(|s| s.scope.node.range().start == call.range().start);
        let mut room = lim.max.saturating_sub(used);
        // A separate argument must also fit at its indentation with a trailing comma.
        if room + indent >= lim.max && !*combine_chain && chains::short_callee(call) {
            room = lim.max.saturating_sub(indent + 1);
        }
        let prefix_room = nested_room();
        // An array inside a function inherits the outer argument width through the opening bracket.
        if prefix_room.is_some()
            && !method
            && call_tries.is_none()
            && single.is_some_and(|arg| chains::chain_operand(arg).text().starts_with(b"["))
        {
            *call_tries = Some(0);
        }
        if call_tries.is_some() {
            let jump = lines.bytes[lines.start..].trim_ascii_start().starts_with(b"return ");
            let remaining = prefix_room.map_or(room, |left| left.min(room.saturating_sub(usize::from(jump))));
            if chains::nested_head_overflows(lim, call, remaining, !lists.is_empty()) {
                // A separate macro cannot shorten an overlong literal. Style 2021 keeps that source row.
                if jump && lines.style == crate::StyleEdition::E2021
                    && let Some(group) = single.and_then(macro_args::call_group)
                    // The last literal has no comma inside the macro.
                    && !macro_args::literals_fit(lim, group, indent.saturating_sub(1), lines.style)
                {
                    return;
                }
                self.vertical = true;
                return;
            }
            self.argument_width = chains::line_width(prefix_room.unwrap_or(room).min(lim.call));
        }
        let column = lines.column() + 1;
        if chains::wide_argument_head(lim, call, room, indent, *combine_chain, prefix_room, column) {
            self.vertical = true;
            return;
        }
        if !*combine_chain || short_statement {
            self.vertical = chains::move_argument(lim, call, room, indent, prefix_room, column, short_statement);
            self.omit_comma = self.vertical && short_statement;
        }
    }
}

struct BrokenChain {
    split_last: Option<usize>,
    span: Range<usize>,
    first_dot: usize,
    indent: ChainIndent,
    assignment: bool,
    root_line: Option<usize>,
}

impl BrokenChain {
    /// Calling a method result ends the continuation, even when the new argument list is empty.
    fn align_returned_call(&mut self, call: SyntaxNode<'_>, lines: &mut Lines<'_>) -> LayoutResult<()> {
        if self.indent == ChainIndent::Continuation
            && self.span.start == call.range().start
            && chains::returned_function(call).is_some()
        {
            lines.depth = lines.depth.checked_sub(1).ok_or_else(|| call.range())?;
            self.indent = ChainIndent::Aligned;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChainIndent {
    Inline,
    KeepFirst,
    Pending,
    Continuation,
    Aligned,
}

struct List {
    kind: ListKind,
    record_callback: bool,
    argument_width: u8,
    omit_comma: bool,
    split_return: bool,
    split_closure: bool,
    first_comma: usize,
    layout: ListLayout,
}

enum ListLayout {
    Horizontal {
        start: usize,
        first_dot: Option<usize>,
    },
    Vertical {
        parent_depth: usize,
        pattern_column: Option<usize>,
        comment_column: Option<usize>,
        element_column: usize,
        alignment: usize,
    },
}

impl List {
    fn record_block(lists: &Lists) -> bool {
        let mut active = lists.iter().rev();
        active
            .next()
            .is_some_and(|l| !l.vertical() && matches!(l.kind, ListKind::ClosureArgument(_)))
            && active.next().is_some_and(|l| l.record_callback)
    }

    /// This horizontal list opened on the current row.
    fn on_row(&self, lines: &Lines<'_>) -> bool {
        matches!(self.layout, ListLayout::Horizontal { start, .. } if start >= lines.start)
    }

    fn match_block(&self, lines: &Lines<'_>) -> bool {
        self.on_row(lines)
            && match self.kind {
                ListKind::ClosureArgument(Some(head)) => head.match_block(),
                ListKind::Arguments { match_block, .. } => match_block,
                _ => false,
            }
    }

    fn vertical(&self) -> bool {
        matches!(self.layout, ListLayout::Vertical { .. })
    }

    /// Only horizontal constructors share the arrow with their contents. A vertical list reserves one comma.
    fn pattern_suffix(&self) -> Option<usize> {
        let ListKind::Types(group) = self.kind else { return None };
        Some(if self.vertical() {
            1
        } else {
            usize::from(group.pattern_suffix?) + 2
        })
    }

    /// An enclosing argument list can move this call intact to a new line.
    fn inline_arguments(&self, lines: &Lines<'_>) -> bool {
        matches!(self.kind, ListKind::Arguments { .. }) && self.on_row(lines)
    }

    fn nested_width(&self, lim: crate::Limits) -> Option<usize> {
        match self.kind {
            ListKind::SingleArgument {
                call_tries: Some(tries),
                ..
            }
            | ListKind::Array {
                elements: Elements::Call { tries },
                ..
            } => Some(usize::from(self.argument_width.saturating_sub(tries))),
            ListKind::Tuple {
                elements: Elements::Call { tries },
                ..
            } => Some(lim.call.saturating_sub(usize::from(tries))),
            _ => None,
        }
    }

    /// Each nested call inherits the remaining width of its argument line.
    /// If the opening parenthesis does not fit, the enclosing list decides where to break.
    fn nested_room(&self, lim: crate::Limits, open: usize, line: usize) -> Option<usize> {
        let ListLayout::Horizontal { start, .. } = self.layout else {
            return None;
        };
        if start < line {
            return None;
        }
        let width = self.nested_width(lim)?;
        let prefix = open - start;
        // A trailing try can leave the callee exactly at the limit with no room for arguments.
        if prefix == width + 1
            && let ListKind::SingleArgument {
                call_tries: Some(1..), ..
            } = self.kind
        {
            return Some(0);
        }
        width.checked_sub(prefix)
    }

    /// The two launch styles omit part of the prefix when measuring a vertical block.
    /// The inner call must use the same room as the block that contains it.
    fn block_allowance(&self, lines: &Lines<'_>) -> usize {
        if !self.vertical() || !self.kind.call() {
            return 0;
        }
        let row = lines.bytes[lines.start..].trim_ascii_start();
        if row.starts_with(b"const {") {
            b"const ".len()
        } else if row.starts_with(b"async move {") {
            b"move ".len()
        } else {
            0
        }
    }

    fn trailing_comma(&self) -> bool {
        !self.omit_comma && !matches!(self.kind, ListKind::Types(group) if !group.trailing_comma)
    }

    /// Compare the emitted width with the width available after punctuation and indentation.
    fn close(
        &self,
        lines: &mut Lines<'_>,
        following: &[u8],
        parents: &Lists,
        offsets: &Commas,
        receiver_comma: bool,
        scratch: &mut Vec<u8>,
    ) {
        let lim = lines.lim;
        let end = lines.bytes.len();
        if self.kind == ListKind::Repeat && !self.vertical() {
            lines.write(b"]");
            return;
        }
        let record = matches!(self.kind, ListKind::Record | ListKind::Variant);
        let (start, first_dot) = match self.layout {
            ListLayout::Horizontal { start, first_dot } => (start, first_dot),
            ListLayout::Vertical {
                parent_depth,
                pattern_column,
                ..
            } => {
                if !lines.at_start() && self.trailing_comma() {
                    lines.write(b",");
                }
                lines.line();
                lines.depth -= 1;
                if let Some(column) = pattern_column {
                    lines.bytes.spaces(column);
                }
                lines.write(&[self.kind.closer()]);
                lines.depth = parent_depth;
                return;
            }
        };
        if let ListKind::Types(group) = self.kind {
            if group.singleton {
                lines.write(b",");
            }
            lines.write(&[self.kind.closer()]);
            return;
        }
        let parent = parents.last();
        // A nested singleton shares its row with all the flat closers. The outer list decides
        // where to put the tuple comma after its element has chosen a layout.
        let sole = parent.is_some_and(|outer| {
            !outer.vertical() && (outer.kind.singleton() || matches!(outer.kind, ListKind::SingleArgument { .. }))
        });
        let nested = self.kind.singleton() && sole;
        // A tuple alone in an array or a call shares the closing punctuation and the enclosing argument width.
        // Only a list that starts on this row can still move a packed tuple intact.
        let tuple_argument = sole
            && matches!(
                self.kind,
                ListKind::Tuple {
                    packed,
                    elements: Elements::Multiple | Elements::Calls(_)
                } if !packed || !parents.iter().rev().nth(1).is_some_and(|outer| {
                    outer.on_row(lines)
                })
            );
        let suffix = match self.kind {
            ListKind::Record if following.starts_with(b"=>") => 5,
            ListKind::Record if self.omit_comma && following.starts_with(b"=") => {
                2 - usize::from(lines.bytes[lines.start..].trim_ascii_start().starts_with(b"let "))
            }
            ListKind::Record if let Some(suffix) = parent.and_then(List::pattern_suffix) => suffix,
            ListKind::Record
                if parent.is_some_and(|outer| matches!(outer.kind, ListKind::SingleArgument { .. }))
                    && !parents
                        .iter()
                        .rev()
                        .nth(1)
                        .is_some_and(|list| list.inline_arguments(lines)) =>
            {
                usize::from(closing_punctuation(lim, following, false, parents.iter().rev()).0)
            }
            ListKind::SingleArgument { .. } if self.omit_comma && following.starts_with(b";") => 0,
            _ if self.kind.call()
                && parent.is_none()
                && following == b")"
                && lines.bytes[lines.start..].trim_ascii_start().starts_with(b".") =>
            {
                1
            }
            _ if nested
                || tuple_argument
                || matches!(
                    self.kind,
                    ListKind::Array {
                        elements: Elements::Multiple,
                        ..
                    }
                ) && parent.is_some_and(|l| !l.vertical() && matches!(l.kind, ListKind::SingleArgument { .. })) =>
            {
                usize::from(closing_punctuation(lim, following, false, parents.iter().rev()).0)
            }
            ListKind::Parameters { suffix, .. } => usize::from(suffix),
            _ => usize::from(following.first().is_some_and(|&byte| {
                matches!(byte, b';' | b'?')
                    || parent.is_some_and(|outer| {
                        outer.vertical()
                            && (byte == b','
                                || (byte == outer.kind.closer() || receiver_comma) && outer.trailing_comma())
                    })
            })),
        };
        let jump = lines.bytes[lines.start..].trim_ascii_start().starts_with(b"return ");
        // An array has an empty callee. Like a short call, it can move a sole chain without adding a comma.
        let chain = matches!(
            self.kind,
            ListKind::SingleArgument {
                combine_chain: true,
                ..
            } | ListKind::Array {
                elements: Elements::Single,
                ..
            }
        ) && first_dot
            .is_some_and(|at| at >= lines.start && at - start <= lim.call && at - lines.start + 2 <= lim.max);
        let comma = matches!(
            self.kind,
            ListKind::Tuple {
                elements: Elements::Single | Elements::Call { .. },
                ..
            }
        );
        // The offsets refer to bytes. Fit a horizontal list in display columns.
        let bytes = end - start;
        let size = if start >= lines.start {
            lines.printed_width(start - lines.start)
        } else {
            bytes
        };
        let rest = record && self.omit_comma && lines.bytes.ends_with(b"..");
        let columns = end - lines.start - (bytes - size)
            + 1
            + suffix
            + usize::from(comma && !nested || jump && suffix != 0 && !chain);
        // A pattern reserves `, ..` before it fits the full field list between the braces.
        // An alternative, a later argument or a separate initializer starts with a fresh budget.
        // A constructor in an expression is a call. Its argument already includes the rest.
        let reserve_rest = rest
            && !parent.is_some_and(|list| matches!(list.kind, ListKind::SingleArgument { .. }))
            && columns <= lim.max
            && start >= lines.start
            && !lines.bytes[lines.start..start]
                .iter()
                .any(|b| matches!(b, b'|' | b',' | b'='));
        let outer_can_wrap = parent.is_some_and(|outer| {
            let ListLayout::Horizontal { start, .. } = outer.layout else {
                return false;
            };
            let argument = offsets
                .range(outer.first_comma..self.first_comma)
                .next_back()
                .map_or(start, |at| at + 2);
            matches!(self.kind, ListKind::Tuple { .. })
                && !matches!(outer.kind, ListKind::SingleArgument { .. })
                && !outer.kind.singleton()
                || self.kind.call()
                    && matches!(outer.kind, ListKind::Arguments { .. })
                    && start >= lines.start
                    && end.saturating_sub(argument) + (lines.depth + 1) * 4 + 2 <= lim.max
        });
        let nested_call = (self.kind.call() || matches!(self.kind, ListKind::Array { .. }))
            && lines.nested_room(parents, start).is_some_and(|room| {
                // Splitting an empty call would put only its closing parenthesis on the next line.
                // Keep both delimiters together and let the parent choose its break.
                size > room
                    || size == room
                        && !(self.omit_comma
                            && matches!(
                                self.kind,
                                ListKind::SingleArgument {
                                    combine_chain: true,
                                    split_method: Some(false),
                                    ..
                                }
                            ))
                        && !(self.nested_width(lim).is_some()
                            && lines.bytes.ends_with(b"()")
                            && !lines.bytes.ends_with(b"!()"))
            });
        let full = nested_call
            || tuple_argument
                && parents.iter().rev().nth(1).is_some_and(|outer| {
                    if let ListLayout::Vertical { parent_depth, .. } = outer.layout {
                        // A separate array uses the full row. Only a call still limits its argument.
                        parent_depth + 1 == lines.depth && parent.is_some_and(|p| p.kind.call()) && size + 2 > lim.call
                    } else {
                        outer
                            .nested_room(lim, start, lines.start)
                            .is_some_and(|room| size + 2 > room)
                    }
                })
            || self.kind == ListKind::Record
                && parent.is_some_and(|list| {
                    (list.inline_arguments(lines) || list.nested_width(lim).is_some())
                        && matches!(list.layout, ListLayout::Horizontal { start, .. }
                            if start >= lines.start && end + 2 > start + list.nested_width(lim).unwrap_or(lim.call))
                })
            || !outer_can_wrap
                && columns + usize::from(record) + 4 * usize::from(reserve_rest) > lim.max
                && !(columns == lim.max + 1
                    && matches!(
                        self.kind,
                        ListKind::SingleArgument {
                            cast: CastLayout::Reused,
                            ..
                        }
                    ))
                && !parent.is_some_and(|p| self.kind.call() && columns <= lim.max + p.block_allowance(lines))
            || if record {
                size.saturating_sub(1)
                    > if self.kind == ListKind::Variant {
                        lim.variant
                    } else {
                        lim.record
                    }
            } else {
                (self.kind.call() || matches!(self.kind, ListKind::Array { .. } | ListKind::Tuple { .. }))
                    && offsets.depth > self.first_comma
                    && size > usize::from(self.argument_width)
            };
        let vertical = start >= lines.start && end > start && full;
        if vertical {
            let fields = lines.bytes.take_suffix(start, scratch);
            lines.line();
            lines.depth += 1;
            let ends = offsets
                .range(self.first_comma..offsets.depth)
                .map(|n| n - start)
                .chain(core::iter::once(fields.len()));
            let packed = self.kind.packed() || rest && fields.len() <= lim.record + 5 && columns < lim.max;
            let mut from = 0;
            for to in ends {
                let field = fields[from..to].trim_ascii_start();
                if packed {
                    lines.packed_separator(chains::row_width(field));
                }
                lines.write(field);
                if !(chain || self.omit_comma && to == fields.len()) {
                    lines.write(b",");
                }
                if !packed {
                    lines.line();
                }
                from = to + 1;
            }
            lines.line();
            lines.depth -= 1;
        } else if matches!(
            self.kind,
            ListKind::Tuple {
                elements: Elements::Single | Elements::Call { .. },
                ..
            }
        ) {
            lines.write(b",");
        } else if record && end > start {
            // A leading block comment reserves six bytes in the list budget, including the space we emitted.
            if self.kind == ListKind::Variant && size + 4 > lim.variant && lines.bytes[start..].starts_with(b" /*") {
                lines.write(b",");
            }
            lines.space();
        }
        lines.write(&[self.kind.closer()]);
    }
}

// A method reserves its tries twice more when deciding whether to keep a block around a record.
fn record_closure_width(lim: crate::Limits, body: SyntaxNode<'_>, suffix: &[u8]) -> Option<usize> {
    let header = chains::record_start(lim, body)?;
    let tries = suffix
        .trim_ascii_start()
        .strip_prefix(b")")
        .map_or(0, |s| s.trim_ascii_start().iter().take_while(|&&b| b == b'?').count());
    Some(header + 2 * tries)
}

/// A single block argument can use the line. A nested call or several arguments share the call width.
fn inline_room(lines: &Lines<'_>, lists: &Lists, suffix: u8) -> usize {
    let lim = lines.lim;
    let end = lines.bytes.len();
    let mut room = lim.max.saturating_sub(end - lines.start);
    for (depth, list) in lists.iter().rev().enumerate() {
        let ListLayout::Horizontal { start, .. } = list.layout else {
            // A vertical argument ends with its comma. The caller closes on the next line.
            if depth == 0 && list.kind.call() && suffix != 0 {
                room += list.block_allowance(lines) + usize::from(suffix - 1);
            }
            break;
        };
        if start < lines.start || !(list.kind.call() || list.kind.tuple_callback()) {
            break;
        }
        if depth == 0
            && let ListKind::ClosureArgument(Some(head)) = list.kind
        {
            room = room.saturating_sub(usize::from(head.method_tries));
        }
        let direct = depth == 0 && (matches!(list.kind, ListKind::Arguments { .. }) || list.kind.tuple_callback());
        let nested = matches!(
            list.kind,
            ListKind::SingleArgument {
                call_tries: Some(_),
                ..
            }
        );
        if depth != 0 && !nested {
            break;
        }
        if depth == 1
            && let Some(width) = list.nested_width(lim)
            && lists
                .last()
                .is_some_and(|l| matches!(l.kind, ListKind::Arguments { .. }))
        {
            // The list can split after a flat callback uses the space for its closing parenthesis.
            // An enclosing call can force the method to stay on a single line.
            let enclosed = lists
                .iter()
                .rev()
                .nth(2)
                .is_some_and(|l| l.kind.call() && !l.vertical());
            let limit = (width + usize::from(suffix)).saturating_sub(usize::from(enclosed));
            room = room.min(limit.saturating_sub(end - start));
        } else if direct || nested {
            // The argument includes one closing parenthesis per inner call. The rest uses only the line width.
            let outside = usize::from(suffix).saturating_sub(depth);
            room = room.min((lim.call + outside).saturating_sub(end - start));
        }
    }
    room
}

fn render<'s>(source: &'s [u8], parts: &mut Parts<'s>, options: Options, depth: usize) -> LayoutResult<Cow<'s, [u8]>> {
    // Only a file can start an expression parse. A closure inside that expression cannot recurse.
    let file = parts.trial.as_ref().map_or_else(
        || {
            parts
                .stack
                .last()
                .is_some_and(|frame| frame.node.kind() == NodeKind::File)
        },
        |trial| trial.file,
    );
    let mut lines = Lines::new(source, parts.edition, options);
    lines.depth = depth;
    if let Input::MacroCall(room) = parts.input {
        lines.group_room = room;
    }
    lines.beside = parts.trial.as_ref().is_some_and(|trial| !trial.moved);
    let lim = lines.lim;
    let mut bodies = Bodies::new();
    let mut lists = Lists::new();
    let mut list_scratch = Vec::new();
    let mut imports = Vec::new();
    let mut commas = Commas::new();
    let mut chains = Stack::<BrokenChain, 2>::new();
    // The end of the last chain that put a method on its own row.
    let mut split_end = None;
    // The source end of a macro call whose output takes more than one row.
    let mut macro_rows = None;
    let mut continuations = Stack::<(Range<usize>, bool), 2>::new();
    let mut type_break = None;
    let mut last_binary_break = 0;
    let mut last_line_break = 0;
    let mut operand_columns = Stack::<(usize, usize), 2>::new();
    let mut guard_end = None;
    let mut commented_arm: Option<SyntaxNode<'_>> = None;
    // The end of the last arm body with a known side.
    let mut placed_arm = None;
    let mut closure_headers = Stack::<(usize, usize, usize), 2>::new();
    let mut keep_closure_block = None;
    let mut inserted_blocks = Stack::<(usize, InsertedBlock), 2>::new();
    let mut associated_bounds = (0, false);
    let mut aligned_bound_end = 0;
    let mut flat_bound_end = 0;
    let mut supertraits: Option<(usize, bool, bool)> = None;
    let mut inline_if_end = 0;
    let mut broken_pattern = Stack::<(usize, bool), 2>::new();
    let mut slice_line = None;
    let mut reused_cast = None;
    let mut field_pattern_end = 0;
    let mut headers = Headers::new();
    let mut try_header = (0, 0);
    let mut result_line = None;
    let mut result_indent = 0;
    let mut return_bounds: Option<type_width::ReturnBounds> = None;
    let mut empty_impl_where = None;
    let mut where_wrap = None;
    // Comments after the last predicate keep the indentation of the where clause.
    let mut where_comments = false;
    let mut previous: Option<Part<'_>> = None;
    let mut scope: Option<SourceScope<'_>> = None;
    // The closing parenthesis of the free derive list of the observed scope.
    let mut free_derive = None;
    let mut assertions = Vec::new();
    let mut statements = Statements::default();
    if let Some(header) = parts.stack.last_mut().and_then(Frame::script_header) {
        lines.script_header(source, header);
    }
    let mut current = parts.read(lim)?;
    let mut after_index = false;
    let mut kept_macro = false;
    while let Some(mut part) = current {
        if where_comments && !matches!(part.role, Role::Comment(_)) {
            where_comments = false;
            lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
        }
        // Calls and chains must see a new match arm's semicolon on the first pass.
        let arm_end = match inserted_blocks.last() {
            Some((end, InsertedBlock::Arm { semicolon: true })) => Some(*end),
            _ => None,
        };
        let line_start = lines.start;
        let observed = parts.observed;
        let statement = parts.statement;
        let control_brace = parts.control_brace;
        let impl_type = parts.impl_type;
        if part.text == b"fn"
            && let Some(frame) = parts.stack.last_mut().filter(|frame| frame.body == Body::Function)
            && let Some(end) = frame.long_signature(lim, lines.depth * 4)
        {
            let signature = &source[part.range.start..end];
            let trimmed = signature.trim_ascii_end();
            part.text = match signature[trimmed.len()..].iter().position(|&b| b == b'\n') {
                Some(at) => &signature[..trimmed.len() + at + 1],
                None => trimmed,
            };
            part.range.end = part.range.start + part.text.len();
            part.role = Role::OriginalSignature;
        }
        // The attributes of a chain come before its receiver. The chain starts on the receiver row.
        let attributed = parts.attributed_chain.take();
        let chain = if matches!(part.role, Role::Attribute { .. }) {
            parts.attributed_chain = parts.chain.take().or(attributed);
            None
        } else {
            parts.chain.take().or(attributed)
        };
        // Remember the starting column before a call or a group can split across lines.
        let mut operand = if chain.is_some() || part.text == b"(" || matches!(part.role, Role::Prefix) {
            parts
                .stack
                .iter()
                .rev()
                .take_while(|f| f.node.range().start == part.range.start)
                .find(|f| match f.node.kind() {
                    NodeKind::Range => chain.is_some() && binary::operator(f.node).is_some(),
                    NodeKind::Binary => binary::cast_operand(f.node).is_some_and(|left| {
                        matches!(
                            chains::chain_operand(left).kind(),
                            NodeKind::Postfix | NodeKind::Aggregate
                        )
                    }),
                    _ => false,
                })
                .map(|f| f.node)
        } else {
            None
        };
        let shape = chain.and_then(|node| {
            parts
                .first_argument
                .take()
                .filter(|s| s.span == node.range())
                .or_else(|| chains::Shape::read(lim, chains::before_indices(node)))
        });
        // Closing punctuation cannot shorten an opaque macro's last line.
        kept_macro &= matches!(part.text, b"?" | b")" | b"]" | b";" | b"(");
        // The next read can enter another field. Take the iterator while the comment still owns it.
        let parameter_note = matches!(part.role, Role::Comment(Kind::BlockComment(Doc::None)))
            && lists
                .last()
                .is_some_and(|l| l.vertical() && matches!(l.kind, ListKind::Parameters { .. }))
            && parts.stack.last().is_some_and(|f| f.body == Body::Function)
            && previous
                .as_ref()
                .is_some_and(|p| p.text != b"(" && (p.text != b"," || p.shares_line(&part, source)));
        if (parameter_note && !part.text.contains(&b'\n')
            || part.ends_row(source)
                && (lines.bytes.last() == Some(&b',')
                    || bodies.last() == Some(&Body::Match) && lines.bytes.ends_with(b"{}"))
                && previous.as_ref().is_some_and(|p| p.shares_line(&part, source)))
            && part.range.start >= lines.comments.0
            && let Some(frame) = parts.stack.last_mut()
            && (matches!(frame.body, Body::Fields | Body::Enum | Body::Match)
                || (matches!(frame.body, Body::Function | Body::FunctionPointer)
                    || matches!(frame.node.kind(), NodeKind::Aggregate | NodeKind::Postfix))
                    && lists.last().is_some_and(|l| l.vertical() && !l.kind.packed()))
            && !attribute_row(frame.node, part.range.start)
            && !lines.continued()
        {
            lines.align_comments(frame.children.clone(), &part, source);
        }
        let call_end = matches!(
            part.role,
            Role::Comment(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None))
        ) && lists.last().is_some_and(|l| l.kind.call())
            && parts.stack.last_mut().is_some_and(|frame| {
                frame.node.kind() == NodeKind::Postfix
                    && trailing_call_comment(frame.children.clone(), part.range.end, source)
            });
        if lines.at_start()
            && !lines.bytes.is_empty()
            && let Some(prev) = &previous
            && blank_line(&source[prev.range.end..part.range.start])
            && prev.keeps_blank_before(&part, options.style_edition, parts.stack.last())
            && !continuations
                .last()
                .is_some_and(|(value, _)| value.start == part.range.start)
        {
            lines.bytes.push(b'\n');
            lines.start = lines.bytes.len();
        }
        statements.start(statement, &lines);
        if matches!(part.role, Role::Word)
            && (lines.depth * 4 + part.text.len() + 6 > lim.max
                || lines.column() + part.text.len() + 4 > lim.max
                || (lines.depth + lists.depth) * 4 + part.text.len() >= lim.max)
        {
            if let Some(statement) = statements.current.as_mut()
                && parts.wide_name(&part, &lines, &lists, statement.scope.node)
            {
                statement.retain |= true;
            } else if !lists.is_empty() && lines.depth * 4 + part.text.len() + 6 > lim.max {
                statements.check_literal(
                    lim,
                    part.text,
                    &lists,
                    lines.depth,
                    options.style_edition,
                    chain.is_some(),
                );
            }
        }
        if let Some(brace) = control_brace {
            let column = if part.text == b"if" && previous.as_ref().is_some_and(|p| p.text == b"else") {
                lines.depth * 4
            } else {
                lines.column()
            };
            headers.push((brace, lines.start, column));
            if part.text == b"try"
                && let Some(frame) = parts.stack.last()
            {
                let suffix = closing_width(lim, &source[frame.node.range().end..]);
                let limit = lim.max.min(lines.column() + inline_room(&lines, &lists, suffix));
                let reserve =
                    2 + usize::from(suffix) + usize::from(previous.as_ref().is_some_and(|p| p.text == b"return"));
                try_header = (brace, limit.saturating_sub(reserve));
            }
        }
        // Measure the suffix before lookahead enters the closure. A vertical caller ends the line with a comma.
        let closure_end = if let Role::Brace(Body::ClosureTail { header: false, width }) = part.role
            && part.text == b"{"
        {
            let end = parts.stack.last().expect("an active closure block").node.range().end;
            let (suffix, chained) = closing_punctuation(lim, &source[end..], true, lists.iter().rev());
            // A macro can observe the braces. Keep the block when the closure fits on one row.
            if matches!(parts.input, Input::MacroCall(_)) {
                part.role = Role::Brace(Body::InlineTail { width, suffix, chained });
            }
            (suffix, chained)
        } else {
            (0, false)
        };
        // Only a keyword of the enclosing expression introduces the condition. A postfix `.await` does not.
        let comment = matches!(
            part.role,
            Role::Comment(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None))
        );
        let condition_note = comment
            && !headers.is_empty()
            && previous.as_ref().is_some_and(|prev| {
                matches!(prev.text, b"if" | b"while" | b"for" | b"await")
                    && parts.stack.last().is_some_and(|frame| {
                        frame.node.kind() == NodeKind::Expression
                            && frame
                                .node
                                .children()
                                .any(|c| matches!(c, Element::Token(Kind::Keyword, r) if r == prev.range))
                    })
            });
        let tries = if comment {
            parts.chain_tries(part.range.start)
        } else {
            0
        };
        let bound = if matches!(part.role, Role::ListOpen(ListKind::Types(_), _)) {
            parts.continued_bound()
        } else {
            None
        };
        // Style 2024 aligns the bounds of an opaque parameter with the parameter itself.
        let aligned_bound = bound.is_some_and(|(owner, path)| {
            opaque_parameter(owner, source)
                && (options.style_edition == crate::StyleEdition::E2024 || path.range().end == owner.range().end)
        });
        // Lookahead leaves the type. Only type arguments and function pointers own these field commas.
        let field_type_end = matches!(part.role, Role::ParametersClose)
            && scope.is_some()
            && bodies.last() == Some(&Body::Fields)
            && parts
                .stack
                .last()
                .is_some_and(|frame| matches!(frame.body, Body::TypeArguments(_) | Body::FunctionPointer));
        // Style 2024 expands an empty loop only when the callback shares the call line.
        if matches!(part.role, Role::Brace(Body::InlineTail { .. }))
            && part.text == b"{"
            && options.style_edition == crate::StyleEdition::E2024
            && lists.last().is_some_and(|list| !list.vertical())
            && parts.stack.iter().rev().nth(1).is_some_and(|f| f.saw_pipe)
            && parts
                .stack
                .iter()
                .rev()
                .nth(2)
                .is_some_and(|f| f.node.kind() == NodeKind::Postfix)
            && parts
                .stack
                .last()
                .and_then(|f| chains::block_tail(f.node))
                .is_some_and(|tail| item_head(tail, source) == b"loop")
        {
            part.role = Role::Brace(Body::Block);
        }
        let mut next = parts.read(lim)?;
        // Rustfmt returns a statement unchanged when a comment stands before its semicolon.
        if matches!(part.role, Role::Comment(_))
            && let Some(end) = next.as_ref().filter(|p| p.text == b";").map(|p| p.range.end)
            && let Some(statement) = statements.current.as_mut()
            && statement.scope.end == end
            && keeps_semicolon_comment(statement.scope.node, source)
        {
            statement.retain |= true;
        }
        let mut split_empty = false;
        let mut control_open = false;
        while headers.last().is_some_and(|&(at, _, _)| {
            at < part.range.start || at == part.range.start && matches!(part.role, Role::Brace(_))
        }) {
            if let Some((at, start, column)) = headers.pop()
                && at == part.range.start
            {
                if at == try_header.0 {
                    // A multiline type cannot share the closing angle bracket's line with a block body.
                    split_empty = start != lines.start || lines.column() >= try_header.1;
                    if start != lines.start
                        || matches!(part.role, Role::Brace(Body::InlineTail { width, suffix, .. })
                            if lines.column() + 3 + usize::from(width - suffix) > try_header.1)
                    {
                        part.role = Role::Brace(Body::Block);
                    }
                    continue;
                }
                control_open = matches!(part.role, Role::Brace(Body::Block));
                // An empty block uses the space left by the condition, even when the brace moves down.
                if matches!(part.role, Role::Brace(Body::Block))
                    && let Some(close) = next.as_ref().filter(|n| n.text == b"}")
                {
                    let suffix = usize::from(source[close.range.end..].trim_ascii_start().starts_with(b";"));
                    let used = lines.column() + if start == lines.start { 1 } else { column };
                    split_empty = used + 2 + suffix > lim.max;
                }
                if part.range.start < inline_if_end || start == lines.start && lines.column() + 2 <= lim.max {
                    continue;
                }
                let row = &lines.bytes[lines.start..];
                let tail = row.trim_ascii_start();
                if row.len() + 2 > lim.max && !matches!(part.role, Role::Brace(Body::Impl))
                    || start != lines.start
                        && (matches!(part.role, Role::Brace(Body::Impl))
                            || !lines.extendable()
                            || !matches!(part.role, Role::Brace(Body::Match)) && row.len() - tail.len() > column)
                {
                    lines.line();
                }
            }
        }
        if let Some(width) = impl_type
            && !previous
                .as_ref()
                .is_some_and(|p| p.text == b"!" || matches!(p.role, Role::ImplFor(_)))
        {
            if lines.bytes.len() - lines.start + 1 + usize::from(width) > lim.max {
                lines.type_line((lines.depth + 1) * 4);
            } else {
                lines.space();
            }
        }
        // A macro argument gets a stricter check of the entire group in macro_closure.
        if file
            && scope.is_none()
            && let Some(node) = observed
            && node.range().contains(&part.range.start)
        {
            scope = Some(SourceScope::start(node, &lines));
            free_derive = observable::free_derive(node, parts.rebound);
        }
        // A binding can split after its modifiers. A single identifier has no internal break.
        let mut binding_name = false;
        if matches!(part.role, Role::Word)
            && previous
                .as_ref()
                .is_some_and(|p| matches!(p.text, b"let" | b"mut" | b"ref"))
            && let Some(after) = next.as_ref().filter(|p| matches!(p.text, b";" | b"=" | b":"))
            && let used = lines.column() + 1 + part.text.len()
            && (used >= lim.max || after.text == b":")
            && let Some(statement) = statements.current.as_mut()
            && let prefix = lines.bytes[lines.start..].trim_ascii_start()
            && matches!(prefix, b"let" | b"let mut" | b"let ref" | b"let ref mut")
            && part.text.is_ascii()
        {
            if after.text == b":" {
                // Reserve the colon, space and assignment operator before choosing a type layout.
                if let Some(width) = statement.scope.node.children().find_map(|c| match c {
                    Element::Node(ty)
                        if ty.kind() == NodeKind::Type
                            && ty.range().len() > lim.max.saturating_sub(used + 4) / 3
                            && !ty.text().contains(&b'(') =>
                    {
                        type_width::flat(lim, ty, ty.range().start)
                    }
                    _ => None,
                }) {
                    statement.retain |= used + 4 + usize::from(width) > lim.max;
                }
            } else {
                if prefix != b"let" {
                    lines.line();
                }
                binding_name = true;
            }
        }
        // Include the space before measuring a call that starts the condition.
        if matches!(part.role, Role::Word)
            && let Some(keyword) = previous
                .as_ref()
                .filter(|p| matches!(p.text, b"if" | b"match" | b"while" | b"in"))
            && let Some(&(brace, _, _)) = headers.last()
        {
            let space = usize::from(keyword.text != b"in");
            if lines.column() + space + part.text.len() > lim.max
                && part.text.is_ascii()
                && (next.as_ref().is_some_and(|p| p.range.start == brace)
                    || matches!(keyword.text, b"if" | b"match") && chain.is_some())
            {
                // A loop can move a long name to a continuation. An if condition must follow its keyword.
                let indent = (lines.depth + 1) * 4;
                if keyword.text == b"while" && indent + part.text.len() <= lim.max {
                    lines.line();
                    lines.bytes.spaces(indent);
                } else if let Some(statement) = statements.current.as_mut()
                    && (statement.scope.node.range().start == keyword.range.start
                        || keyword.text == b"in" && statement.scope.node.text().starts_with(b"for ")
                        || matches!(keyword.text, b"if" | b"match")
                            && statement.scope.node.children().any(|c| {
                                matches!(c, Element::Node(n)
                                if n.kind() == NodeKind::Expression && n.range().start == keyword.range.start)
                            }))
                {
                    statement.retain |= true;
                }
            } else if chain.is_some() {
                lines.space();
            }
        }
        if let (Some(chain), Some(node)) = (shape, chain) {
            // A call in a block has its own column even while the outer list stays open.
            // A horizontal argument list can still split at its commas and reset the receiver column.
            let mut column = if !chain.record_closure()
                && lists.last().is_some_and(|list| {
                    list.on_row(&lines)
                        && !(matches!(
                            list.kind,
                            ListKind::SingleArgument {
                                combine_chain: true,
                                ..
                            }
                        ) && chain.split_in_argument(lim, (lines.depth + 1) * 4))
                }) {
                0
            } else {
                lines.column()
            };
            let indent = (lines.depth + 1) * 4;
            let tail = source[node.range().end..].trim_ascii_start();
            let following = tail.first().copied();
            // A field name, borrow or range can precede the receiver. The list still prints its comma.
            let upper_bound = previous.as_ref().is_some_and(|p| {
                matches!(p.role,
                Role::Binary(range) if range.kind() == NodeKind::Range
                    && continuations.last().is_some_and(|(span, _)| *span == range.range()))
            });
            let argument_comma = lists.last().is_some_and(|list| {
                matches!(list.layout, ListLayout::Vertical { parent_depth, .. }
                    if parent_depth + 1 + usize::from(upper_bound) == lines.depth)
                    && list.trailing_comma()
                    && following.is_some_and(|b| b == b',' || b == list.kind.closer())
            });
            let arm_comma = !lines.at_start() && previous.as_ref().is_some_and(|p| matches!(p.role, Role::ArmArrow(_)));
            let jump = previous.as_ref().is_some_and(|p| p.text == b"return");
            if jump {
                lines.space();
                column = lines.column();
            }
            let binding = previous.as_ref().is_some_and(|p| {
                matches!(p.role,
                Role::ValueAfter(value, true) if value.range() == chain.span)
            });
            let suffix = if node.range().end > chain.span.end && index_assignment(tail) {
                b" = ".len()
            } else {
                usize::from(
                    arm_comma || binding || following == Some(b';')
                        || following == Some(b')') && previous.as_ref().is_some_and(|p| matches!(p.role, Role::Binary(_)))
                        // A vertical array replaces its closing bracket with a comma on this row.
                        || following == Some(b']') && !argument_comma || arm_end == Some(chain.span.end),
                ) + usize::from(jump)
            };
            if let Some(statement) = statements.current.as_mut() {
                let direct = statement.scope.node.range().start == chain.span.start;
                if direct || binding {
                    statement.retain |= chain.string_receiver_overflows(lim, indent, options.style_edition);
                }
                statement.retain |= chain.retain_statement(
                    lim,
                    node,
                    lines.column(),
                    indent,
                    suffix + usize::from(argument_comma),
                    direct,
                    lines.at_start() || jump || previous.as_ref().is_some_and(|p| matches!(p.text, b"if" | b"match")),
                );
            }
            let assignment = parts.decided != Some(chain.span.start) && previous.as_ref().is_some_and(|p| {
                matches!(p.role, Role::ValueAfter(value, _) if value.range() == chain.span
                    && binary::assignment(p.text)
                    && chain.move_after_assignment(lim, value, column, indent, suffix, suffix != 0 && options.style_edition == crate::StyleEdition::E2021))
            });
            if assignment {
                lines.bytes.truncate(lines.bytes.len() - 1);
                lines.line();
                lines.depth += 1;
                column = indent;
            }
            if let Some(statement) = statements.current.as_mut()
                && (binding || statement.scope.node.range().start == chain.span.start)
            {
                statement.chain = Some((chain.span.end, lines.start));
            }
            let callback = chain.closure_call().is_some();
            let reserve = if column == 0
                && (callback || chain.argument_method(lim).is_some() || chain.packed.is_some() || chain.method_body())
            {
                if chain.packed.is_some()
                    || chain.method_body()
                    || lists.last().is_some_and(|list| {
                        // A short wrapper permits a method break. A packed argument needs the opposite layout.
                        matches!(list.kind, ListKind::SingleArgument { combine_chain, .. } if combine_chain == callback)
                    })
                {
                    column = lines.column();
                }
                // A new closure block puts the caller's punctuation on the closing brace line.
                let end = inserted_blocks.last().map_or(source.len(), |&(end, _)| end);
                usize::from(closing_punctuation(lim, &source[chain.span.end..end], false, lists.iter().rev()).0)
            } else {
                suffix + usize::from(argument_comma)
            };
            let reserve = if guard_end.is_some_and(|(end, _)| end == chain.span.end) {
                5
            } else {
                reserve
            };
            // A single argument must use the break chosen with its caller's indentation and closing punctuation.
            let split_links = lists
                .last()
                .and_then(|list| {
                    if matches!(
                        list.kind,
                        ListKind::Array {
                            elements: Elements::Single,
                            ..
                        }
                    ) && !list.vertical()
                        && lists
                            .iter()
                            .rev()
                            .nth(1)
                            .and_then(|outer| outer.nested_room(lim, lines.bytes.len(), lines.start))
                            .is_some_and(|room| chain.split_in_array(room))
                    {
                        return Some(true);
                    }
                    if !(matches!(list.layout, ListLayout::Horizontal { start, .. } if start == lines.bytes.len())
                        || matches!(list.layout, ListLayout::Vertical { parent_depth, .. }
                            if parent_depth + 1 == lines.depth && lines.at_start()))
                    {
                        return None;
                    }
                    match list.kind {
                        _ if list.split_closure => Some(false),
                        ListKind::SingleArgument { split_method, .. } => split_method,
                        _ => None,
                    }
                })
                .unwrap_or_else(|| {
                    let indent = (lines.depth + 1) * 4;
                    !chains::method_type_break(lim, node, column, indent + reserve)
                        && (argument_comma && chain.split_before_comma(lim, indent)
                            || chain.split_at(lim, column, indent, reserve))
                        || chain.move_conditional(lim, node, column + reserve, indent + reserve, options.style_edition)
                });
            let split_last = if split_links || assignment {
                None
            } else {
                chain.split_last_list(lim, node, column + reserve, indent + reserve)
            };
            if split_links || assignment || chain.follow_receiver || split_last.is_some() {
                let indent = if !split_links {
                    ChainIndent::Inline
                } else if lines.at_start()
                    && lists
                        .last()
                        .is_some_and(|list| matches!(list.kind, ListKind::ClosureArgument(_)))
                    && chains::align_callback_method(lim, node, lines.column())
                {
                    ChainIndent::Aligned
                } else if lines.column() + chain.receiver <= (lines.depth + 1) * 4 {
                    ChainIndent::KeepFirst
                } else {
                    ChainIndent::Pending
                };
                chains.push(BrokenChain {
                    split_last,
                    root_line: chain.block_root().then_some(lines.start),
                    span: chain.span,
                    first_dot: chain.first_dot,
                    indent,
                    assignment,
                });
            } else if operand.is_some_and(|node| node.kind() == NodeKind::Binary) {
                // An enclosing call can split its arguments without splitting the receiver.
                operand = None;
            }
        }
        if let Some(node) = operand {
            operand_columns.push((node.range().end, lines.column()));
        }
        let ends_supertraits = supertraits.take_if(|bounds| bounds.0 == part.range.start).is_some();
        if ends_supertraits {
            lines.depth -= 1;
            lines.line();
        }
        match part.role {
            // An explicit field pattern starts one level below its attribute. A shorthand name stays aligned.
            Role::Word
                if previous
                    .as_ref()
                    .is_some_and(|p| matches!(p.role, Role::Attribute { .. }))
                    && next.as_ref().is_some_and(|p| p.text == b":")
                    && parts
                        .stack
                        .last()
                        .is_some_and(|f| f.node.kind() == NodeKind::PatternField) =>
            {
                lines.bytes.spaces((lines.depth + 1) * 4);
                lines.write(part.text);
            }
            Role::TraitColon { width, end } => {
                lines.write(b":");
                let header = lines.bytes[lines.start..].trim_ascii_start();
                let prefix = header.windows(6).position(|w| w == b"trait ").map_or(6, |at| at + 6);
                if lines.column() + 1 + usize::from(width) + prefix > lim.max {
                    lines.depth += 1;
                    lines.line();
                    let single = !source[part.range.end..end].contains(&b'+');
                    supertraits = Some((end, lines.column() + usize::from(width) > lim.max, single));
                } else {
                    lines.space();
                }
            }
            Role::TraitBound => {
                if supertraits.is_some_and(|(_, split, _)| split) && !lines.extendable() {
                    lines.line();
                } else {
                    lines.space();
                }
                lines.write(b"+ ");
            }
            Role::AssociatedBound(item) => {
                let continued = continuations.last().is_some_and(|(span, _)| *span == item.range());
                if !continued && part.range.start >= associated_bounds.0 {
                    let (end, width) = type_width::bounds_tail(lim, item, part.range.start);
                    let comma = lists
                        .last()
                        .is_some_and(|list| list.vertical() && list.trailing_comma());
                    // Both launch styles measure the trait list without the opaque type prefix.
                    let limit = if opaque_parameter(item, source) {
                        lim.max + 5
                    } else if result_line == Some(lines.start) {
                        lim.max + 3
                    } else {
                        lim.max
                    };
                    // A split callable does not force a break inside its return type.
                    let split = end == aligned_bound_end
                        || part.range.start >= flat_bound_end
                            && (lines.at_start() || lines.column() + width + usize::from(comma) > limit);
                    associated_bounds = (end, split);
                    if split && !(opaque_parameter(item, source) && options.style_edition == crate::StyleEdition::E2024)
                    {
                        lines.depth += 1;
                        continuations.push((part.range.start..end, false));
                    }
                }
                let split = if continued {
                    !lines.extendable()
                } else {
                    associated_bounds.1
                        && !(options.style_edition == crate::StyleEdition::E2024
                            && opaque_parameter(item, source)
                            && !lines.at_start()
                            && lines.extendable())
                };
                if split {
                    lines.line();
                } else {
                    lines.space();
                }
                lines.write(b"+");
                if !next.as_ref().is_some_and(|p| matches!(p.role, Role::Comment(_))) {
                    lines.space();
                }
            }
            Role::OpenPipe(node) => {
                if previous.as_ref().is_some_and(|p| matches!(p.role, Role::Word)) {
                    lines.space();
                }
                lines.write(b"|");
                // An enclosing call can keep a closure on its own line. A block inside that call starts a new line.
                let tail = source[node.range().end..].trim_ascii_start().starts_with(b"}");
                if !next.as_ref().is_some_and(|p| p.text == b"|")
                    && let ListKind::Parameters { flat, result, .. } = parameters(lim, node)
                    && (lists
                        .last()
                        .is_some_and(|l| l.split_closure && matches!(l.kind, ListKind::Arguments { .. }))
                        || !lists.last().is_some_and(|l| l.on_row(&lines))
                            && (split_record_parameter(lim, node)
                                || lines.column()
                                    + usize::from(flat)
                                    + usize::from(!tail)
                                    + result.map_or(4, |w| {
                                        7 + usize::from(w) + usize::from(lists.last().is_some_and(List::vertical))
                                    })
                                    > lim.max))
                {
                    closure_headers.push((node.range().start, lines.column(), lines.start));
                }
            }
            Role::ClosureComma(id) => {
                if !next.as_ref().is_some_and(|p| p.text == b"|") {
                    lines.write(b",");
                    if let Some(&(_, column, _)) = closure_headers.last().filter(|&&(start, ..)| start == id) {
                        lines.line();
                        lines.bytes.spaces(column);
                    } else {
                        lines.space();
                    }
                }
            }
            Role::ClosePipe(node, borrowed) => {
                lines.write(b"|");
                if let Some((_, _, first_line)) = closure_headers.pop_if(|(start, ..)| *start == node.range().start) {
                    // One parameter can span several lines. Align the return arrow after any signature break.
                    if first_line != lines.start && next.as_ref().is_some_and(|p| p.text == b"-") {
                        lines.line();
                        lines.bytes.spaces(lines.depth * 4 + closure_offset(lim, node));
                    }
                    // A split parameter list keeps the original block around a match.
                    keep_closure_block = next.as_ref().map(|p| p.range.start);
                    let tail = next.as_ref().is_some_and(|p| p.text == b"{")
                        && source[node.range().end..].trim_ascii_start().starts_with(b"}");
                    if (tail || lists.last().is_some_and(List::vertical))
                        && lines.column() + 1 + usize::from(!tail) + lines.depth * 4 > lim.max
                        && let Some(statement) = statements.current.as_mut()
                    {
                        statement.retain |= true;
                    }
                }
                lines.space();
                let tail = chains::closure_tail(node);
                // The width of an assignment body whose value takes one row.
                let assigned = tail
                    .filter(|&body| {
                        binary::operator(body).is_some_and(binary::assignment)
                            && binary::right_operand(body).is_some_and(|value| {
                                !chains::Shape::read(lim, chains::chain_operand(value)).is_some_and(|s| s.wraps(lim, 0))
                            })
                    })
                    .and_then(|body| chains::operand_width(lim, body));
                if let Some(body) = tail.filter(|&body| binary::starts_with_block(body)) {
                    // Adding braces here changes the parse. Keep the statement if the argument cannot fit.
                    if chains::operand_width(lim, body).is_some_and(|w| lines.column() + w >= lim.max)
                        && let Some(statement) = statements.current.as_mut()
                    {
                        statement.retain |= true;
                    }
                } else if scope.is_none()
                    && let Some(body) = tail
                    && (body.kind() == NodeKind::Aggregate && List::record_block(&lists)
                        || chains::multiline_closure_body(lim, body)
                        || chains::wrapped_call_width(lim, body).is_some_and(|width| {
                            let suffix =
                                closing_punctuation(lim, &source[node.range().end..], true, lists.iter().rev()).0;
                            width + usize::from(suffix) > inline_room(&lines, &lists, suffix)
                        })
                        || options.style_edition == crate::StyleEdition::E2021
                            && chains::is_if(body)
                            && lists
                                .last()
                                .is_some_and(|l| matches!(l.kind, ListKind::ClosureArgument(_)))
                            && short_if_width(lim, body).is_some_and(|width| {
                                let suffix =
                                    closing_punctuation(lim, &source[node.range().end..], true, lists.iter().rev()).0;
                                lines.column() + usize::from(width) + usize::from(suffix) > lim.max
                            })
                        || chains::multiline_loop(body).is_some_and(|keyword| {
                            keyword != b"loop"
                                || !borrowed
                                    && options.style_edition == crate::StyleEdition::E2024
                                    && lists.last().is_some_and(|list| list.kind.call() && !list.vertical())
                        })
                        || lists
                            .last()
                            .is_none_or(|l| matches!(l.kind, ListKind::ClosureArgument(_)))
                            && body.kind() == NodeKind::Postfix
                            && (body.range().len() > 20 || body.text().contains(&b'/'))
                            && chains::Shape::read(lim, body).is_some_and(|s| s.wraps(lim, 0))
                        // A body without braces takes one row outside a macro (`rewrite_closure_expr` of rustfmt).
                        // An assignment takes one row when it fits.
                        || lists.is_empty()
                            && !matches!(parts.input, Input::MacroCall(_))
                            && body.kind() == NodeKind::Binary
                            && !binary::flat_value(lim, body)
                            && !assigned.is_some_and(|width| {
                                let end = closing_punctuation(lim, &source[node.range().end..], true, lists.iter().rev());
                                lines.column() + width + usize::from(end.0) <= lim.max
                            })
                        || lists.is_empty()
                            && !(matches!(parts.input, Input::MacroCall(_)) && body.descendants().any(chains::is_closure))
                            && chains::binary_body_width(lim, body).or(assigned).is_some_and(|width| {
                                lines.column()
                                    + width
                                    + usize::from(
                                        closing_punctuation(lim, &source[node.range().end..], true, lists.iter().rev())
                                            .0,
                                    )
                                    > lim.max
                            })
                        || lists.last().is_none_or(List::vertical)
                            && chains::is_match(body)
                            && chains::match_first_line(lim, body).is_some_and(|w| {
                                lines.column() + w > if lists.is_empty() { lim.max + 2 } else { lim.max }
                            })
                        || lists.last().is_some_and(|list| {
                            // The block closes before any punctuation from the enclosing call.
                            let limit = inserted_blocks.last().map_or(source.len(), |&(end, _)| end);
                            let suffix = source[node.range().end..limit].trim_ascii_start();
                            if (list.kind.call() || list.kind.tuple_callback())
                                && chains::flat_closure_body(lim, body)
                                    .or_else(|| list.kind.tuple_callback().then(|| chains::operand_width(lim, body))?)
                                    .or_else(|| record_closure_width(lim, body, suffix))
                                    .or_else(|| {
                                        matches!(list.kind, ListKind::ClosureArgument(Some(h))
                                            if h.call || list.vertical() && chains::method_call(body))
                                        .then(|| chains::operand_width(lim, body))?
                                    })
                                    .or_else(|| {
                                        matches!(list.kind, ListKind::ClosureArgument(_))
                                            .then(|| chains::simple_method_width(lim, body))?
                                    })
                                    .is_some_and(|width| {
                                        let end = closing_punctuation(lim, suffix, true, lists.iter().rev()).0;
                                        width + usize::from(end) > inline_room(&lines, &lists, end)
                                    })
                            {
                                return true;
                            }
                            if list.match_block(&lines) && chains::is_match(body) {
                                return true;
                            }
                            if matches!(list.kind, ListKind::ClosureArgument(_))
                                && let Some(width) = chains::predicate_width(lim, body)
                                && lines.column()
                                    + width
                                    + usize::from(closing_punctuation(lim, suffix, true, lists.iter().rev()).0)
                                    > lim.max
                            {
                                return true;
                            }
                            if let ListLayout::Horizontal { start, .. } = list.layout
                                && start >= lines.start
                                && matches!(list.kind, ListKind::Arguments { .. })
                                && suffix
                                    .strip_prefix(b",")
                                    .unwrap_or(suffix)
                                    .trim_ascii_start()
                                    .starts_with(b")")
                            {
                                if let Some((head, _)) = chains::record_argument(lim, body) {
                                    return lines.bytes.len() - start + usize::from(head) > lim.call;
                                }
                                return chains::closure_call_width(lim, body).is_some_and(|width| {
                                    lines.bytes.len() - start + width > lim.call
                                        || chains::method_call(body)
                                            && (body.text().ends_with(b"()")
                                                || chains::simple_method_width(lim, body).is_some())
                                            && lines.column()
                                                + width
                                                + usize::from(
                                                    closing_punctuation(lim, suffix, true, lists.iter().rev()).0,
                                                )
                                                > lim.max
                                });
                            }
                            false
                        }))
                    && next.as_ref().is_some_and(|p| p.range.start == body.range().start)
                {
                    lines.write(b"{");
                    lines.line();
                    lines.depth += 1;
                    inserted_blocks.push((body.range().end, InsertedBlock::Closure));
                }
            }
            Role::RecordValue(value) if value.kind() == NodeKind::Pattern => {
                field_pattern_end = value.range().end;
                lines.write(b":");
                if lines.column() + 1 + record_pattern_width(lim, value, lines.depth * 4) > lim.max {
                    lines.line();
                    lines.depth += 1;
                    continuations.push((value.range(), false));
                } else {
                    lines.space();
                }
            }
            Role::RecordValue(value) => {
                lines.write(b":");
                let column = lines.column() + 1;
                let call = value.kind() == NodeKind::Postfix;
                let delimited = call || value.kind() == NodeKind::Aggregate;
                if column + value.range().len() + 1 > lim.max
                    && lists.last().is_some_and(List::vertical)
                    && let Some(width) = chains::record_value_head(lim, value, lim.max.saturating_sub(column))
                    && column + width + usize::from(!call) > lim.max
                {
                    let receiver = chains.last().is_some_and(|chain| part.range.start < chain.first_dot);
                    // Raw strings stay beside the field name. Style 2024 also keeps quoted strings there.
                    let keep_literal = match value.single_token() {
                        Some(Kind::Literal(Literal::RawStr)) => true,
                        Some(Kind::Literal(Literal::Str)) => options.style_edition == crate::StyleEdition::E2024,
                        _ => false,
                    };
                    let indent = (lines.depth + 1) * 4;
                    if !keep_literal && indent + width + usize::from(receiver) <= lim.max + usize::from(delimited) {
                        lines.line();
                        if delimited {
                            lines.depth += 1;
                            continuations.push((value.range(), false));
                        } else {
                            lines.bytes.spaces(indent);
                        }
                    } else {
                        if (receiver || !keep_literal)
                            && let Some(statement) = statements.current.as_mut()
                        {
                            statement.retain |= true;
                        }
                        lines.space();
                    }
                } else {
                    lines.space();
                }
            }
            Role::WhereColon(ref bounds) => {
                lines.write(b":");
                let column = lines.column() + 1;
                let indent = (lines.depth + 1) * 4;
                where_wrap = None;
                if let Some(list) = lists.last().filter(|l| matches!(l.kind, ListKind::Generics { .. })) {
                    // Only a vertical parameter list can split the bounds of an individual parameter.
                    if list.vertical()
                        && let Some(bounds) = bounds
                        && lines.depth * 4 + usize::from(bounds.width) >= lim.max
                    {
                        // The first bound of a parameter takes the continuation indent like a where bound.
                        where_wrap = Some((indent, source.len(), bounds.first_inputs));
                    }
                } else if let Some(bounds) = bounds
                    && part.range.start >= flat_bound_end
                    && column + usize::from(bounds.width) + 1 > lim.max
                {
                    let fits = indent + usize::from(bounds.width) < lim.max;
                    let move_first = fits || column + usize::from(bounds.first) + 1 > lim.max;
                    if !fits {
                        where_wrap = Some((
                            indent + 4 * usize::from(move_first),
                            bounds.break_until,
                            bounds.first_inputs,
                        ));
                    }
                    if move_first {
                        lines.type_line(indent);
                    }
                }
                if !next
                    .as_ref()
                    .is_some_and(|p| matches!(p.role, Role::WhereComma | Role::WhereEnd))
                {
                    lines.space();
                }
            }
            Role::WhereBound => {
                if let Some((indent, end, _)) = where_wrap
                    && part.range.start < end
                    && !lines.extendable()
                {
                    lines.type_line(indent);
                } else {
                    lines.space();
                }
                lines.write(b"+ ");
            }
            Role::WhereStart(Some((width, end)))
                if source[end..].trim_ascii_start().starts_with(b";")
                    && lines.column()
                        + usize::from(width)
                        + usize::from(!previous.as_ref().is_some_and(|p| p.text == b"="))
                        < lim.max =>
            {
                empty_impl_where = Some((end, 0));
                flat_bound_end = end;
                lines.space();
                lines.write(b"where ");
            }
            Role::WhereStart(Some((width, end)))
                if headers.last().is_some_and(|&(_, start, _)| start == lines.start) =>
            {
                // Rustfmt measures this header without its block indentation or its braces.
                let used = lines.bytes[lines.start..].trim_ascii_start().len() + usize::from(width);
                empty_impl_where = Some((end, used));
                lines.space();
                lines.write(b"where");
                if used > lim.max {
                    lines.line();
                    lines.depth += 1;
                } else {
                    flat_bound_end = end;
                    lines.space();
                }
            }
            Role::WhereStart(_) => {
                let row = lines.bytes[lines.start..].trim_ascii_start();
                // A split parameter list can share its last line with where. A return type cannot.
                let declaration = row.starts_with(b">")
                    && parts
                        .stack
                        .iter()
                        .rev()
                        .find(|f| f.node.kind() == NodeKind::Item)
                        .is_some_and(|f| matches!(f.body, Body::Trait | Body::Fields | Body::Enum | Body::TypeAlias));
                if declaration
                    || previous.as_ref().is_some_and(|p| {
                        matches!(p.role, Role::TypeEquals { .. })
                            || matches!(p.role, Role::ParametersClose)
                                && row == b")"
                                && !parts
                                    .stack
                                    .iter()
                                    .rev()
                                    .find(|f| f.body == Body::Function)
                                    .is_some_and(|f| {
                                        f.node
                                            .child_nodes()
                                            .any(|ty| ty.kind() == NodeKind::Type && ty.range().end == p.range.end)
                                    })
                    })
                {
                    lines.space();
                } else {
                    lines.line();
                }
                lines.write(b"where");
                lines.line();
                lines.depth += 1;
            }
            Role::WhereEnd
                if let Some((end, used)) = empty_impl_where
                    && end == part.range.start =>
            {
                if used > lim.max {
                    lines.depth -= 1;
                }
                if used >= lim.max {
                    lines.line();
                }
            }
            Role::LetElse { attributed } => {
                let row = &lines.bytes[lines.start..];
                let continued = statements
                    .current
                    .as_ref()
                    .is_some_and(|s| s.scope.line_start != lines.start);
                // Style 2021 counts the attribute lines as part of the binding.
                if statements.current.as_ref().is_some_and(|s| s.wrapped_pattern)
                    || lines.column() + 8 > lim.max
                    || (continued && !row.trim_ascii_start().starts_with(b"let ")
                        || attributed && options.style_edition == crate::StyleEdition::E2021)
                        && (row.len() - row.trim_ascii_start().len() != lines.depth * 4
                            || !row.ends_with(b")") && !row.ends_with(b"]") && !row.ends_with(b"}"))
                {
                    lines.line();
                } else {
                    lines.space();
                }
                lines.write(b"else");
            }
            Role::DeclaredType { ty, item } => {
                lines.write(b":");
                let column = lines.column() + 1;
                let indent = (lines.depth + 1) * 4;
                // Fields reserve a comma. Constants and statics reserve a space and the equals sign.
                let limit = lim.max.saturating_sub(1 + usize::from(item));
                if column + 3 * ty.range().len() > limit
                    && let Some(width) = type_width::flat(lim, ty, ty.range().start).map(usize::from)
                    && column + width > limit
                    && indent + width < lim.max
                    && (width <= lim.call || !type_width::breaks_tuple(lim, ty))
                {
                    if item && let Some(at) = type_width::inner_break(lim, ty, limit.saturating_sub(column)) {
                        type_break = Some(at);
                    } else {
                        lines.type_line(indent);
                    }
                }
                lines.space();
            }
            Role::ValueAfter(value, semicolon) => {
                if part.text == b"="
                    && let Some(statement) = statements.current.as_mut()
                    && statement.scope.line_start != lines.start
                    && !lines.bytes[lines.start..].trim_ascii_start().starts_with(b"let ")
                    && source[value.range().end..].trim_ascii_start().starts_with(b"else")
                {
                    statement.wrapped_pattern = true;
                }
                lines.space();
                lines.write(part.text);
                let column = lines.bytes.len() - lines.start + 1;
                let indent = (lines.depth + 1) * 4;
                let signature = if semicolon && chains::is_closure(value) && statements.current.is_some() {
                    move_signature(lim, value, column, indent)
                } else {
                    None
                };
                let iterator = part.text == b"in"
                    && value.kind() == NodeKind::Postfix
                    && chains::Shape::read(lim, value).is_some_and(|s| {
                        s.move_iterator(
                            lim,
                            value,
                            column,
                            indent,
                            options.style_edition == crate::StyleEdition::E2021,
                        )
                    });
                let first_overflows = value.kind() == NodeKind::Binary
                    && next.as_ref().is_some_and(|first| {
                        if matches!(first.role, Role::Word) && first.range.start == value.range().start {
                            column + first.text.len() > lim.max
                                && indent + first.text.len() <= lim.max
                                && !first.text.contains(&b'\n')
                        } else {
                            value.range().len() + column > lim.max
                                && binary::wrapped_left_width(lim, value)
                                    .is_some_and(|width| column + width > lim.max && indent + width <= lim.max)
                        }
                    });
                // A chain that keeps its source moves below the binding only as one row that fits there and not here
                // (`choose_rhs`).
                let kept = (value.kind() == NodeKind::Postfix && chains::commented_method(value)).then(|| {
                    let end = usize::from(source[value.range().end..].trim_ascii_start().starts_with(b";"));
                    !value.text().contains(&b'\n')
                        && chains::token_width(value.text())
                            .is_some_and(|width| column + width + end > lim.max && indent + width + end <= lim.max)
                });
                let call = if part.text == b"=" && kept.is_none() {
                    chains::binding_call_head(lim, value, lim.max.saturating_sub(column))
                } else {
                    None
                };
                if let Some(statement) = statements.current.as_mut() {
                    statement.retain |= call.is_some_and(|head| indent + head > lim.max);
                    // A literal needs room for the semicolon. Raw strings and style 2024 strings can exceed the margin.
                    if semicolon
                        && part.text == b"="
                        && indent + value.range().len() >= lim.max
                        && let Some(Kind::Literal(kind)) = value.single_token()
                        && matches!(
                            kind,
                            Literal::Str | Literal::ByteStr | Literal::RawByteStr | Literal::CStr | Literal::RawCStr
                        )
                    {
                        statement.retain |=
                            chains::string_overflow(lim, value.text(), indent, options.style_edition, false);
                    }
                }
                // A line comment can share the equals sign's line. Indent through the end of the value.
                if let Some(comment) = next
                    .as_ref()
                    .filter(|p| part.text == b"=" && matches!(p.role, Role::Comment(_)))
                {
                    let mut inline = part.shares_line(comment, source);
                    let mut separate = false;
                    if inline
                        && parts
                            .stack
                            .last()
                            .is_some_and(|f| matches!(f.node.kind(), NodeKind::Item | NodeKind::Let))
                        && let Some(width) = chains::token_width(comment.text)
                    {
                        // Reserve one continuation indent and the semicolon before fitting either part.
                        let used = column + width + 4 + usize::from(semicolon);
                        inline = used <= lim.max;
                        separate = inline
                            && matches!(comment.role, Role::Comment(Kind::BlockComment(_)))
                            && (initializer_width(lim, value).is_none_or(|w| used + 1 + w > lim.max)
                                || !semicolon
                                    && value.kind() == NodeKind::Postfix
                                    && chains::Shape::read(lim, value).is_some_and(|s| s.wraps(lim, used + 1)));
                    }
                    if !inline
                        || separate
                        || matches!(comment.role, Role::Comment(Kind::LineComment(_)))
                        || source[comment.range.end..value.range().start]
                            .trim_ascii_start()
                            .starts_with(b"//")
                    {
                        if !inline {
                            lines.line();
                        }
                        lines.depth += 1;
                        continuations.push((value.range(), false));
                    }
                } else {
                    let predicted = column >= lim.max
                        || iterator
                        || first_overflows
                        || call.is_some_and(|head| column + head > lim.max)
                        || kept.unwrap_or_else(|| {
                            signature.unwrap_or_else(|| {
                                chains::move_value(
                                    lim,
                                    value,
                                    column,
                                    indent,
                                    usize::from(semicolon),
                                    options.style_edition,
                                )
                            })
                        });
                    let start = value.range().start;
                    let forced = parts.trial.as_ref().filter(|t| t.value == start).map(|t| t.moved);
                    let moved = if let Some(moved) = forced {
                        parts.decided = Some(start);
                        moved
                    } else if parts.level() <= TRIALS
                        && part.text == b"="
                        && semicolon
                        && lists.is_empty()
                        && kept.is_none()
                        && signature.is_none()
                        // A call or a method chain. A `let`-`else` places its value by another rule.
                        && value.kind() == NodeKind::Postfix
                        && !source[value.range().end..].trim_ascii_start().starts_with(b"else")
                        // The rule only moves a value. An upper bound of an unmeasured value joins its source rows.
                        && !predicted
                        && let measured = chains::operand_width(lim, value)
                        && let width = measured.unwrap_or_else(|| {
                            value.text().split(|&b| b == b'\n').map(|row| row.trim_ascii().len() + 1).sum::<usize>() - 1
                        })
                        && column + width >= lim.max
                        && indent + width < lim.max
                        && let Some((node, depth)) = statements.current.as_ref().map(|s| (s.scope.node, s.depth))
                        && parts.moves_to_one_row(lim, options, (node, depth, file), value, measured.is_some())
                    {
                        parts.decided = Some(start);
                        true
                    } else {
                        predicted
                    };
                    if moved {
                        lines.line();
                        lines.depth += 1;
                        continuations.push((value.range(), false));
                    } else {
                        lines.space();
                    }
                    if let Some(trial) = parts.trial.as_mut().filter(|t| t.value == start) {
                        trial.mark = Some(lines.bytes.len());
                    }
                }
            }
            // The binding reserves `@ ` before it formats the nested pattern. The leading space can need a break.
            Role::Infix
                if part.text == b"@"
                    && let Some(Role::ListOpen(ListKind::Types(group), _)) = next.as_ref().map(|n| &n.role)
                    && let Some(list) = lists.last()
                    && list.vertical()
                    && let limit = if list.kind == ListKind::Record {
                        lim.max
                            + 4 * usize::from(continuations.last().is_some_and(|(r, _)| r.contains(&part.range.start)))
                    } else {
                        lim.max - 1
                    }
                    && lines.column() + 2 + usize::from(group.width) == limit =>
            {
                lines.line();
                lines.write(b"@ ");
            }
            Role::Alternative {
                arm,
                remaining,
                next,
                end,
            } => {
                // A separate field value keeps the width of its original field.
                let field = end <= field_pattern_end;
                let separate = field && continuations.last().is_some_and(|(r, _)| r.end == field_pattern_end);
                let limit = if separate {
                    lim.max + 4
                } else if field && arm {
                    lim.max
                } else {
                    lim.max
                        .saturating_sub(
                            lists
                                .last()
                                .and_then(List::pattern_suffix)
                                .unwrap_or(if arm { 5 } else { 2 }),
                        )
                };
                // A row that starts by closing an alternative breaks the pattern. An `else` row starts with the brace
                // of the previous block.
                let row = lines.bytes[lines.start..].trim_ascii_start();
                if let Some((width, packed)) = remaining
                    && (lines.column() + width > limit
                        || matches!(row.first(), Some(b')' | b']' | b'}')) && !row.starts_with(b"} else"))
                {
                    broken_pattern.push((end, packed));
                }
                // A nested pattern breaks on its own. The enclosing pattern keeps its own break.
                while broken_pattern.pop_if(|&(stop, _)| stop < end).is_some() {}
                if broken_pattern.last().is_some_and(|&(stop, packed)| {
                    stop == end && (!packed || next.is_some_and(|width| lines.column() + 3 + width > limit))
                }) {
                    lines.line();
                    if field && !separate {
                        lines.bytes.spaces((lines.depth + 1) * 4);
                    }
                } else {
                    lines.space();
                }
                lines.write(b"| ");
            }
            Role::Guard(condition) => {
                let short = lines.bytes[lines.start..].trim_ascii_start().len() <= 4;
                let split_pattern = !short
                    && (broken_pattern.iter()).any(|&(end, _)| previous.as_ref().is_some_and(|p| p.range.end == end));
                if split_pattern
                    || binary::multiline_guard(lim, condition)
                    || next
                        .as_ref()
                        .is_some_and(|p| matches!(p.role, Role::OriginalExpression) && p.text.contains(&b'\n'))
                    || chains::guard_width(lim, condition).is_some_and(|width| lines.column() + 4 + width + 5 > lim.max)
                    || !short && guard_rows(condition, options, lines.edition)
                {
                    if short {
                        lines.space();
                    } else {
                        lines.line();
                        lines.depth += 1;
                    }
                    guard_end = Some((condition.range().end, !short));
                } else {
                    lines.space();
                }
                lines.write(b"if");
                lines.space();
            }
            Role::ShortIf { width, end } => {
                if previous.as_ref().is_some_and(|p| matches!(p.role, Role::Word)) {
                    lines.space();
                }
                // A vertical parent ends the row at the argument comma.
                let suffix = closing_punctuation(lim, &source[end..], false, lists.iter().rev()).0;
                let width = usize::from(width) + usize::from(suffix);
                if lines.column() + width > lim.max
                    && previous
                        .as_ref()
                        .is_some_and(|p| matches!(p.role, Role::ValueAfter(_, _)))
                    && (lines.depth + 1) * 4 + width <= lim.max
                {
                    lines.bytes.truncate(lines.bytes.len() - 1);
                    lines.line();
                    lines.bytes.spaces((lines.depth + 1) * 4);
                }
                let arm_body =
                    bodies.last() == Some(&Body::MatchArm) && previous.as_ref().is_some_and(|p| p.text == b"{");
                let kept_closure = options.style_edition == crate::StyleEdition::E2021
                    && (matches!(inserted_blocks.last(), Some((stop, InsertedBlock::Closure)) if *stop == end)
                        || previous
                            .as_ref()
                            .is_some_and(|p| matches!(p.role, Role::Brace(Body::ClosureTail { .. })))
                            && !matches!(bodies.last(), Some(Body::ClosureTail { .. })));
                if !arm_body && !kept_closure && lines.column() + width <= lim.max {
                    inline_if_end = end;
                }
                lines.write(b"if");
                part.role = Role::Word;
            }
            // If neither position fits an indivisible right operand, preserve the original binary tail.
            Role::Binary(root)
                if root.kind() == NodeKind::Binary
                    && lists.is_empty()
                    && let Some(left) = previous.as_ref()
                    && let Some(right) = next.as_ref()
                    && matches!(left.role, Role::Word)
                    && matches!(right.role, Role::Word)
                    && root.range() == (left.range.start..right.range.end)
                    && lines.column() == lines.depth * 4 + left.text.len()
                    && lines.column() + part.text.len() + 2 + right.text.len() > lim.max
                    && (lines.depth + 1) * 4 + part.text.len() + 1 + right.text.len() > lim.max =>
            {
                lines.raw(&source[left.range.end..right.range.end]);
                part.range = root.range();
                part.text = root.text();
                part.role = Role::OriginalExpression;
                next = parts.read(lim)?;
            }
            Role::Binary(root) => {
                let span = root.range();
                let range = root.kind() == NodeKind::Range;
                let active = continuations
                    .last()
                    .is_some_and(|(group, binary)| *binary && *group == span);
                let value_operator = binary::arithmetic_or_bitwise(part.text);
                let outer_list = (value_operator
                    || part.text == b"as"
                    // Split the argument list before splitting a range or its enclosing index.
                    || range && lists.iter().rev().take(2).any(|list| list.inline_arguments(&lines)))
                    && next.as_ref().is_none_or(|p| p.text != b"match")
                    && lists.last().is_some_and(|list| {
                        list.on_row(&lines)
                            // A callee of fewer than four characters keeps its sole binary argument beside it, and
                            // the operators break (`combine_arg_with_callee`).
                            && !matches!(list.kind, ListKind::SingleArgument { combine_chain: true, binary: true, .. })
                            && (list.kind.call()
                                || matches!(
                                    list.kind,
                                    ListKind::Array { .. } | ListKind::Tuple { .. } | ListKind::Record
                                ))
                    });
                let suffix = source[span.end..].trim_ascii_start();
                // A grouped receiver reserves its closing parenthesis and the punctuation after the chain.
                let reserve = if guard_end.is_some_and(|(end, _)| end == span.end) {
                    5
                } else if suffix.starts_with(b")")
                    && let Some(chain) = chains
                        .last()
                        .filter(|c| c.span.start < span.start && span.end < c.first_dot)
                {
                    1 + usize::from(matches!(
                        source[chain.span.end..].trim_ascii_start().first(),
                        Some(b';' | b',')
                    ))
                } else if suffix.starts_with(b",") && lists.last().is_some_and(List::vertical) {
                    1
                } else if suffix.starts_with(b")")
                    // An enclosing call that opened on another row does not reserve these parentheses.
                    && (range || lists.last().is_none_or(|list| !list.on_row(&lines)))
                    && !matches!(inserted_blocks.last(), Some((end, InsertedBlock::Closure)) if *end == span.end)
                {
                    // Each enclosing binary expression still needs its closing parenthesis.
                    let mut end = span.end;
                    let mut groups = 0;
                    // Two frames per level cover a full line of opening parentheses.
                    for frame in parts.stack.iter().rev().take(2 * lim.max) {
                        if frame.node.range().start > span.start || frame.node.kind() == NodeKind::Binary {
                            continue;
                        }
                        if frame.node.kind() != NodeKind::Aggregate
                            || frame.body == Body::Tuple
                            || !frame.node.text().starts_with(b"(")
                        {
                            break;
                        }
                        groups += 1;
                        end = frame.node.range().end;
                    }
                    groups + usize::from(closing_punctuation(lim, &source[end..], false, lists.iter().rev()).0)
                } else {
                    usize::from(
                        suffix.starts_with(b";")
                            && !matches!(inserted_blocks.last(), Some((end, InsertedBlock::Closure)) if *end == span.end),
                    )
                };
                // A cast or range after a split call counts its last row against the original expression width.
                let start = if range || part.text == b"as" {
                    operand_columns
                        .pop_if(|&(end, _)| end == span.end)
                        .map_or(0, |(_, column)| column)
                } else {
                    0
                };
                let offset = if span.start < last_line_break { start } else { 0 };
                let available = lim
                    .max
                    .saturating_sub(lines.bytes.len() - lines.start + reserve + offset);
                // A short prefix can keep the next operand. A final word still needs its full line budget.
                let past_indent = lines.column() > (lines.depth + 1) * 4;
                if active
                    || part.text == b"as"
                        && lists.last().is_some_and(|l| {
                            matches!(
                                l.kind,
                                ListKind::SingleArgument {
                                    cast: CastLayout::Split(_),
                                    ..
                                }
                            )
                        })
                        && matches!(suffix.first(), Some(b')' | b','))
                        && span.start >= last_line_break
                    || !outer_list
                        && (root.kind() == NodeKind::Binary
                            && binary::breakable(part.text)
                            && span.start < last_line_break
                            && last_line_break < part.range.start
                            && past_indent
                            || (span.start..part.range.start).contains(&last_binary_break)
                                && (value_operator || binary::left_value_broke(root, last_binary_break))
                            || (past_indent
                                || range
                                || next.as_ref().is_some_and(|p| {
                                    p.range.end == span.end
                                        && (root.kind() != NodeKind::LetChain || p.text.len() + 4 > available)
                                }))
                                && binary::wraps(lim, root, part.range.start, available))
                {
                    if !active {
                        continuations.push((span, true));
                        lines.depth += 1;
                    }
                    last_binary_break = part.range.start;
                    lines.line();
                } else if !range || previous.as_ref().is_some_and(|p| p.text.ends_with(b".")) {
                    lines.space();
                }
                lines.write(part.text);
                if !range {
                    lines.space();
                }
            }
            Role::RepeatSeparator(array) => {
                lines.write(b";");
                if array && lists.last().ok_or_else(|| part.range.clone())?.vertical() {
                    lines.line();
                } else if type_break == Some(part.range.start) {
                    lines.type_line((lines.depth + 1) * 4);
                } else {
                    lines.space();
                }
            }
            Role::IndexOpen(node) => {
                let tail = source[node.range().end..].trim_ascii_start();
                let (suffix, chained) = closing_punctuation(lim, tail, false, lists.iter().rev());
                let suffix = if index_assignment(tail) {
                    b" = ".len()
                } else {
                    usize::from(suffix) + usize::from(chained)
                };
                let indent = (lines.depth + 1) * 4;
                let room = lim.max.saturating_sub(lines.column() + suffix);
                if node.range().end - part.range.start > room / 3
                    && !lists.last().is_some_and(
                        |l| l.on_row(&lines),
                    )
                    && chains::index_width(lim, node)
                        .is_some_and(|width| width > room && indent + width + suffix <= lim.max)
                    // Moving the brackets saves no line if the index still splits inside a method.
                    && !node.child_nodes().nth(1).is_some_and(|index| {
                        let inner = chains::chain_operand(index);
                        inner.kind() == NodeKind::Postfix && chains::Shape::read(lim, inner).is_some_and(|s| s.wraps(lim, indent + 2 + suffix))
                    })
                {
                    lines.line();
                    lines.bytes.spaces(indent);
                }
                lines.write(b"[");
            }
            Role::ReturnBound
                if let Some(bounds) = return_bounds.filter(|c| c.split_bounds && part.range.start < c.end) =>
            {
                if lines.bytes[lines.start..].trim_ascii() == b">" {
                    lines.space();
                } else {
                    lines.line();
                    if bounds.hanging != 0 {
                        lines.bytes.spaces(lines.depth * 4 + bounds.hanging);
                    }
                }
                lines.write(b"+ ");
            }
            Role::EmptyCall(owner, function) => {
                let signature = function.then_some(owner);
                part = next
                    .take()
                    .filter(|p| p.text == b")")
                    .ok_or_else(|| part.range.clone())?;
                next = parts.read(lim)?;
                let result = match signature
                    .filter(|_| next.as_ref().is_some_and(|p| p.text == b"-"))
                    .map(|a0| parameters(lim, a0))
                {
                    Some(ListKind::Parameters {
                        result: Some(width), ..
                    }) => 3 + usize::from(width),
                    _ => 0,
                };
                let after = lines.column() + 2;
                let split = if let Some(node) = signature.filter(|_| after + result > lim.max) {
                    return_bounds = type_width::ReturnBounds::read(
                        lim,
                        node,
                        lines.depth * 4,
                        after,
                        lines.style == crate::StyleEdition::E2021,
                    );
                    // Keep empty parameters together when the result must break inside its type arguments.
                    match return_bounds {
                        Some(c) => c.split_params,
                        None if lines.depth * 4 + result > lim.max => !node.children().any(|c| {
                            matches!(c, Element::Node(n) if n.kind() == NodeKind::Type
                                && n.descendants().any(|ty| ty.kind() == NodeKind::Generics))
                        }),
                        None => true,
                    }
                } else {
                    false
                };
                let field = lists
                    .last()
                    .is_some_and(|list| list.kind == ListKind::Record && list.vertical())
                    && next
                        .as_ref()
                        .is_some_and(|p| matches!(p.role, Role::RecordClose | Role::RecordComma));
                // A value already below the field name gets the full continuation line.
                let argument = previous.as_ref().is_some_and(|p| p.text == b">")
                    && lists.last().is_some_and(|list| list.kind.call() && list.vertical());
                let comma =
                    argument || field && !continuations.last().is_some_and(|(span, _)| span.end == part.range.end);
                let suffix = statements.chain_suffix(next.as_ref().is_some_and(|p| p.text == b"."), &lines);
                let call = signature.is_none()
                    && after >= lim.max
                    && lines.printed_width(0)
                        + 2
                        + suffix
                        + usize::from(comma || next.as_ref().is_some_and(|p| p.text == b";"))
                        > lim.max
                    && (lists.is_empty()
                        || continuations.last().is_some_and(|(r, _)| r.end == part.range.end)
                        || field
                        || argument
                        || after > lim.max
                            && lists
                                .last()
                                .is_some_and(|l| matches!(l.kind, ListKind::ClosureArgument(_)))
                        || headers
                            .last()
                            .is_some_and(|&(brace, _, _)| next.as_ref().is_some_and(|p| p.range.start == brace)));
                let split_path = signature.is_none()
                    && previous.as_ref().is_some_and(|p| p.text == b">")
                    && lines.bytes[lines.start..].trim_ascii_start() == b">"
                    && after
                        > lines.path_room(
                            &lists,
                            usize::from(
                                closing_punctuation(lim, &source[part.range.end..], false, lists.iter().rev()).0,
                            ),
                        );
                // The empty parentheses of a returned function split only when they do not fit after the callee.
                // Rustfmt also splits them below a receiver, because it adds the column of the receiver to the row of
                // the method (`wrap_items`). A list that starts on this row breaks first.
                let returned = signature.is_none() && chains::returned_function(owner).is_some() && {
                    if let Some(chain) = chains.last_mut() {
                        chain.align_returned_call(owner, &mut lines)?;
                    }
                    let reserve = closing_punctuation(lim, &source[part.range.end..], false, lists.iter().rev()).0;
                    after + usize::from(reserve) > lim.max && !lists.last().is_some_and(|list| list.on_row(&lines))
                };
                if call || split_path || returned || split && options.style_edition == crate::StyleEdition::E2021 {
                    lines.write(b"(");
                    lines.line();
                    lines.write(b")");
                } else {
                    lines.write(b"()");
                    let brace = signature.is_some() && next.as_ref().is_some_and(|p| p.text == b"{");
                    if split || brace && lines.column() + 2 > lim.max {
                        lines.line();
                        if split && brace {
                            lines.bytes.spaces(lines.depth * 4 + 1);
                        }
                    }
                }
                if result > 0
                    && (lines.depth * 4 + result <= lim.max
                        || return_bounds.is_some_and(|b| b.split_bounds && !b.vertical && part.range.end < b.end))
                {
                    result_line = Some(lines.start);
                    // Only a separate return line reserves the indentation again before the brace.
                    result_indent = if split { lines.depth * 4 } else { 0 };
                }
            }
            Role::ListOpen(kind, vertical) | Role::CallOpen(kind, vertical, _, _) => {
                // Only a horizontal parent shares its closing parenthesis and suffix with the nested pattern.
                let mut kind = kind;
                if let ListKind::Types(group) = &mut kind {
                    if let Some(parent) = lists.last()
                        && let ListKind::Types(outer) = parent.kind
                        && let Some(suffix) = outer.pattern_suffix
                    {
                        group.pattern_suffix = Some(if parent.vertical() {
                            0
                        } else if outer.close == b']' && options.style_edition == crate::StyleEdition::E2021 {
                            suffix
                        } else {
                            suffix.saturating_add(1)
                        });
                    } else if group.pattern_suffix.is_some()
                        && (part.range.end <= field_pattern_end
                            || group.pattern_suffix == Some(1) && lines.bytes[lines.start..].contains(&b'='))
                    {
                        // A field value or a condition inside an initializer has its own line budget.
                        group.pattern_suffix = None;
                    }
                }
                let mut start = ListStart {
                    kind,
                    split_closure: false,
                    vertical,
                    argument_width: chains::line_width(lim.call),
                    omit_comma: matches!(kind, ListKind::Parameters { variadic: true, .. } | ListKind::Repeat),
                };
                // A sole call in an array inherits the width that a call around the array leaves.
                if matches!(
                    kind,
                    ListKind::Array {
                        elements: Elements::Call { .. },
                        ..
                    }
                ) && let Some(room) = lines.nested_room(&lists, lines.bytes.len() + 1)
                {
                    start.argument_width = start.argument_width.min(chains::line_width(room.saturating_sub(1)));
                }
                // A sole record in an array takes rows of its own when its opening row passes the width that a call
                // around the array leaves (`last_item_shape` of rustfmt).
                if matches!(
                    kind,
                    ListKind::Array {
                        elements: Elements::Single,
                        ..
                    }
                ) && let Some(room) = lines.nested_room(&lists, lines.bytes.len() + 1)
                    && let Some((head, _)) = (parts.stack.iter().rev())
                        .take_while(|frame| frame.node.range().start >= part.range.end)
                        .last()
                        .and_then(|element| chains::record_argument(lim, element.node))
                {
                    start.vertical |= usize::from(head) + 1 > room;
                }
                // Decide a row of calls before the first element spends the remaining space on its own arguments.
                match kind {
                    ListKind::Array {
                        elements: Elements::Calls(width),
                        ..
                    }
                    | ListKind::Tuple {
                        elements: Elements::Callback(width),
                        ..
                    } => {
                        start.vertical |=
                            usize::from(width) > lim.call || lines.column() + usize::from(width) + 2 > lim.max;
                    }
                    ListKind::Array {
                        elements: Elements::Range(width),
                        ..
                    } => {
                        let width = usize::from(width);
                        start.vertical |=
                            lines.column() + width + 2 > lim.max && (lines.depth + 1) * 4 + width + 2 <= lim.max;
                        start.omit_comma = true;
                    }
                    ListKind::Tuple {
                        elements: Elements::Calls(width),
                        ..
                    } if let Some(parent) = lists.last()
                        && (matches!(parent.kind, ListKind::Array { .. }) && parent.kind.singleton()
                            || matches!(parent.kind, ListKind::SingleArgument { .. })) =>
                    {
                        let width = usize::from(width) + 2;
                        start.vertical |= lines.column() + width > lim.max
                            || !parent.vertical()
                                && lists
                                    .iter()
                                    .rev()
                                    .nth(1)
                                    .and_then(|outer| outer.nested_room(lim, lines.bytes.len(), lines.start))
                                    .is_some_and(|room| width + 1 > room);
                    }
                    _ => {}
                }
                if let Role::CallOpen(_, _, call, fit) = part.role {
                    if let Some(chain) = chains.last_mut() {
                        chain.align_returned_call(call, &mut lines)?;
                    }
                    // Do not introduce a trailing comma around opaque input visible to an attribute macro.
                    start.vertical |= scope.is_none() && matches!(fit, CallFit::OpaqueGroup);
                    // Punctuation after an inserted block belongs to its closing line.
                    let limit = inserted_blocks.last().map_or(source.len(), |&(end, _)| end);
                    // A receiver can end its own line before the tries and semicolon of the full chain.
                    if !vertical
                        && matches!(kind, ListKind::Arguments { .. })
                        && let suffix = source[call.range().end..limit].trim_ascii_start()
                        && matches!(suffix.first(), Some(b'?' | b'.'))
                        && !chains::method_call(call)
                    {
                        let reserve = if suffix.starts_with(b".") {
                            usize::from(chains.last().is_some_and(|chain| {
                                chain.span.start == call.range().start
                                    && source[chain.span.end..].trim_ascii_start().starts_with(b";")
                            }))
                        } else {
                            usize::from(closing_punctuation(lim, suffix, false, lists.iter().rev()).0)
                        };
                        let used = lines.column() + 2 + reserve;
                        start.argument_width = chains::line_width(lim.max.saturating_sub(used).min(lim.call));
                    }
                    start.fit_call(
                        (call, fit),
                        &lines,
                        &lists,
                        &mut statements,
                        &source[..limit],
                        arm_end.is_some(),
                    );
                    // Style 2021 can start a record receiver on the opening line of a macro.
                    if matches!(parts.input, Input::MacroCall(_))
                        && options.style_edition == crate::StyleEdition::E2021
                        && call.range().end == source.len()
                        && matches!(kind, ListKind::SingleArgument { .. })
                        && let Some(record) = chains::sole_argument(call).and_then(|arg| arg.method_receiver())
                        && chains::record_start(lim, record)
                            .is_some_and(|head| head <= lim.call && lines.column() + 1 + head <= lim.max)
                    {
                        start.vertical = false;
                    }
                    // A receiver that ends at the margin still needs the chain's final semicolon.
                    if !start.vertical
                        && matches!(kind, ListKind::SingleArgument { .. })
                        && !matches!(fit, CallFit::NestedFunction(..))
                        && let tail = source[call.range().end..limit].trim_ascii_start()
                        && (tail.starts_with(b".")
                            || lines.bytes.ends_with(b">")
                                && tail
                                    .strip_prefix(b"?")
                                    .is_some_and(|s| s.trim_ascii_start().starts_with(b".")))
                        && chains.last().is_some_and(|chain| {
                            chain.span.start == call.range().start
                                && !matches!(chain.indent, ChainIndent::Continuation | ChainIndent::Aligned)
                                && source[chain.span.end..].trim_ascii_start().starts_with(b";")
                        })
                        && (chains::method_argument_width(lim, call).is_some_and(|width| {
                            lines.column() + width + 2 + usize::from(tail.starts_with(b"?")) == lim.max
                        }) || lines.bytes.ends_with(b">")
                            && chains::nested_head_overflows(
                                lim,
                                call,
                                lim.max.saturating_sub(lines.column() + 3),
                                true,
                            ))
                    {
                        start.vertical = true;
                    }
                    // The chain used only the last opening parenthesis when it measured this line.
                    if chains.last().is_some_and(|c| c.split_last == Some(call.range().end)) {
                        start.vertical = true;
                        start.split_closure = false;
                    }
                    // The final method first tries to extend the receiver's closing row.
                    // If the method itself cannot fit there, it gets a full continuation line.
                    if chains.last().is_some_and(|chain| {
                        chain.indent == ChainIndent::Aligned && chain.split_last.is_none() && chain.span == call.range()
                    }) && let Some(ending) = lines.bytes[..lines.start]
                        .strip_suffix(b"\n")
                        .and_then(|text| text.rsplit(|&b| b == b'\n').next())
                    {
                        let closing = ending
                            .trim_ascii_start()
                            .iter()
                            .all(|b| matches!(b, b'}' | b')' | b']' | b'?'));
                        let after_open = lines.column() + 1 + lines.depth * 4 + 1;
                        let reserve = usize::from(
                            closing_punctuation(lim, &source[call.range().end..limit], false, lists.iter().rev()).0,
                        );
                        if after_open + reserve <= lim.max {
                            if let CallFit::Closure(open, head) = fit
                                && !vertical
                                && (!start.vertical || closing)
                            {
                                let receiver = if closing { ending.len() } else { lines.depth * 4 + 1 };
                                let inner = receiver + lines.column() + 1 + usize::from(open);
                                let wraps = head.wraps(lim, inner);
                                // Moving the callback below the method can recover the outer argument line.
                                start.vertical = usize::from(open) > lim.call
                                    || inner + reserve + 1 > lim.max
                                    || start.vertical && !wraps;
                                start.split_closure = !start.vertical && wraps;
                            } else if !start.vertical
                                && matches!(kind, ListKind::Arguments { packed: false, .. })
                                && closing
                                && ending.trim_ascii_start().len() >= 2
                            {
                                start.vertical = chains::closing_row_width(lim, call, part.range.end)
                                    .is_some_and(|width| lines.column() + 2 + ending.len() + width > lim.max);
                            }
                        }
                    }
                }
                let kind = start.kind;
                if matches!(kind, ListKind::Types(g) if g.close == b')')
                    && previous
                        .as_ref()
                        .is_some_and(|p| p.text == b"let" || type_width::separate_prefix(p.text))
                {
                    lines.space();
                }
                // Style 2021 measures each slice element with the same width before joining the elements.
                let mut column = lines.column();
                if matches!(kind, ListKind::Types(_))
                    && options.style_edition == crate::StyleEdition::E2021
                    && let Some(parent) = lists.last()
                    && matches!(parent.kind, ListKind::Types(g) if g.close == b']')
                    && let ListLayout::Horizontal { start, .. } = parent.layout
                    && start >= lines.start
                {
                    let element = commas
                        .range(parent.first_comma..commas.depth)
                        .next_back()
                        .map_or(start, |at| at + 2);
                    column = column.saturating_sub(element - start + 1);
                }
                let comments = if part.text == b"(" && matches!(kind, ListKind::Types(_) | ListKind::Parameters { .. })
                {
                    next.as_ref().and_then(|first| parts.input_comments(first))
                } else {
                    None
                };
                let mut vertical = start.vertical && comments.is_none()
                    || match kind {
                        ListKind::Types(_) if let Some((text, _)) = comments => {
                            text.starts_with(b"//")
                                || lists.is_empty() && !text.contains(&b'\n') && column + text.len() + 3 > lim.max
                        }
                        ListKind::Parameters { .. } if comments.is_some() => false,
                        ListKind::ClosureArgument(head) => {
                            lists.last().is_some_and(|list| list.split_closure)
                                || head.is_some_and(|h| {
                                    let tail = matches!(part.role, Role::CallOpen(_, _, call, _)
                                        if source[call.range().end..].trim_ascii_start().starts_with(b"}")
                                            || source[call.range().end..].trim_ascii_start().starts_with(b"as")
                                            || inserted_blocks.last().is_some_and(|&(end, _)| end == call.range().end));
                                    h.wraps_at(lim, column + 1, tail)
                                })
                        }
                        ListKind::Generics { width, owner } => {
                            let reserve = match owner {
                                GenericOwner::Function { brace: true } => 4,
                                GenericOwner::Function { brace: false } | GenericOwner::TraitAlias => 2,
                                GenericOwner::Impl2021 => 5,
                                GenericOwner::Item => 0,
                            };
                            column + usize::from(width) + reserve > lim.max
                        }
                        ListKind::TupleFields { width } => column + usize::from(width) + 3 > lim.max,
                        ListKind::Parameters { suffix, flat, .. } => {
                            flat != 0
                                && (lines.bytes[lines.start..].trim_ascii_start() == b">"
                                    || column + 2 + usize::from(flat) + usize::from(suffix) > lim.max)
                        }
                        ListKind::Types(_) if type_break == Some(part.range.start) => true,
                        ListKind::Types(_) if return_bounds.is_some_and(|c| c.group == Some(part.range.start)) => true,
                        // A flat bound or predicate already includes the widths of its nested types.
                        ListKind::Types(_)
                            if part.range.start < flat_bound_end
                                || return_bounds.is_some_and(|c| part.range.start < c.flat_end) =>
                        {
                            false
                        }
                        ListKind::Types(_)
                            if let Some(c) = return_bounds.filter(|c| c.open == Some(part.range.start)) =>
                        {
                            c.vertical
                        }
                        // With multiple bounds the reference remeasures the trait at the continuation indentation.
                        ListKind::Types(g)
                            if let Some((owner, path)) = bound
                                && owner.kind() == NodeKind::Type
                                && !next.as_ref().is_some_and(|p| matches!(p.role, Role::ParametersClose))
                                && type_width::trait_arguments(path) == Some(part.range.start)
                                && let Some(width) = type_width::flat(lim, path, path.range().start) =>
                        {
                            let split = g.multiline
                                || if aligned_bound {
                                    column + usize::from(g.width) + 1 > lim.max + 5
                                } else {
                                    (lines.depth + 1) * 4 + usize::from(width) > lim.max
                                };
                            if !split {
                                flat_bound_end = path.range().end;
                            } else if aligned_bound && path.range().end < owner.range().end {
                                aligned_bound_end = owner.range().end;
                            }
                            split
                        }
                        ListKind::Types(g) if part.range.start < try_header.0 => {
                            g.multiline || column + usize::from(g.width) > try_header.1
                        }
                        ListKind::Types(g)
                            if g.close == b'>'
                                && g.inner_prefix.is_none()
                                && lines.bytes[lines.start..].ends_with(b"::")
                                && let Some(room) = lists
                                    .last()
                                    .and_then(|l| l.nested_room(lim, lines.bytes.len(), lines.start)) =>
                        {
                            // A nested expression path fits its type arguments before inserting the two colons.
                            let limit = if room == 0 {
                                (lim.max + 1).saturating_sub(column)
                            } else {
                                room + 2
                            };
                            g.multiline || usize::from(g.width) > limit
                        }
                        ListKind::Types(g)
                            if g.close == b'>'
                                && let Some(ListKind::SingleArgument {
                                    cast: CastLayout::Split(reserve),
                                    ..
                                }) = lists.last().map(|l| l.kind) =>
                        {
                            g.multiline || column + usize::from(g.width) + usize::from(reserve) > lim.max
                        }
                        ListKind::Types(g) => {
                            // Rustfmt first measures a function result without the preceding closing parenthesis and space.
                            let limit = if let Some(suffix) = g.pattern_suffix {
                                lim.max.saturating_sub(usize::from(suffix))
                            } else if !closure_headers.is_empty()
                                && (g.pattern_list || g.close == b'>')
                                && !lists.last().is_some_and(|list| matches!(list.kind, ListKind::Types(_)))
                            {
                                // Only the outer parameter reserves the pipes, space, brace and suffix.
                                lim.max - 5 + usize::from(g.close == b'>')
                            } else if result_line == Some(lines.start) {
                                lim.max + 3
                            } else if g.close == b'>' && lines.bytes[lines.start..].ends_with(b"::")
                                || g.close == b')'
                                    && lists.last().is_some_and(|list| {
                                        matches!(list.layout,
                                    ListLayout::Horizontal { start, .. } if lines.bytes[..start].ends_with(b"::<"))
                                    })
                            {
                                // Rustfmt measures expression path arguments before inserting the two colons.
                                lim.max + 2
                            } else if part.range.start < associated_bounds.0 && !associated_bounds.1 {
                                lim.max + 1
                            } else {
                                lim.max
                            };
                            !next.as_ref().is_some_and(|p| matches!(p.role, Role::ParametersClose))
                                && (g.multiline
                                    || g.inner_prefix
                                        .is_none_or(|prefix| column + usize::from(prefix) + 1 > limit)
                                        && column + usize::from(g.width) + 1 > limit
                                        // A callback's outer argument list cannot move a pattern on a later line.
                                        && !lists.last().is_some_and(|list| {
                                            matches!(list.layout, ListLayout::Horizontal { start, .. }
                                                if !matches!(list.kind, ListKind::Types(_))
                                                && (!g.pattern_list && !lines.bytes[lines.start..].ends_with(b"::")
                                                    || g.pattern_suffix.is_none() && start >= lines.start))
                                        }))
                        }
                        _ => false,
                    };
                if column + 1 > lim.max + 2
                    && part.text == b"<"
                    && lines.bytes[lines.start..].ends_with(b"::")
                    && let Some(statement) = statements.current.as_mut()
                {
                    // Even before the path separator, the opening bracket cannot fit.
                    statement.retain |= true;
                }
                if let ListKind::Types(g) = kind
                    && let Some(inner) = g.method_type
                    && g.inner_prefix.is_none()
                {
                    // A method on its own continuation line gets the full line for its opening parenthesis.
                    let dot = lines.bytes[lines.start..]
                        .iter()
                        .rposition(|&b| b == b'.')
                        .unwrap_or(lines.depth * 4);
                    let reserve = usize::from(dot > lines.depth * 4);
                    vertical = false;
                    if column + usize::from(g.width) + 1 + reserve > lim.max
                        && dot + usize::from(inner) + reserve <= lim.max
                        && let Some(statement) = statements.current.as_mut()
                    {
                        statement.retain |= true;
                    }
                }
                let record = matches!(kind, ListKind::Record | ListKind::Variant);
                if record
                    || (matches!(kind, ListKind::Tuple { .. }) || kind.closer() == b']')
                        && previous.as_ref().is_some_and(|p| {
                            keyword_before_group(p.text)
                                || p.text.starts_with(b"'")
                                    && lines.bytes[lines.start..].trim_ascii_start().starts_with(b"break ")
                        })
                {
                    lines.space();
                }
                lines.write(part.text);
                let split_return = if let ListKind::Types(group) = kind
                    && let Some(width) = group.result
                {
                    let available = (if aligned_bound { lim.max + 5 } else { lim.max }).saturating_sub(column + 1);
                    let result = 4 + usize::from(width);
                    let closing_line = if vertical {
                        (lines.depth + usize::from(bound.is_some() && !aligned_bound)) * 4 + 1
                    } else {
                        2
                    };
                    result <= available
                        && result + closing_line > available
                        && !(vertical
                            && !aligned_bound
                            && bound.is_some_and(|(owner, _)| opaque_parameter(owner, source))
                            && result + closing_line <= lim.max)
                } else {
                    false
                };
                if vertical
                    && !aligned_bound
                    && let Some((ty, _)) = bound
                    && ty.kind() == NodeKind::Type
                    && !continuations.last().is_some_and(|(span, _)| *span == ty.range())
                {
                    lines.depth += 1;
                    continuations.push((ty.range(), false));
                }
                lists.push(List {
                    kind,
                    record_callback: !vertical
                        && matches!(part.role, Role::CallOpen(_, _, _, CallFit::RecordCallback(_))),
                    argument_width: start.argument_width,
                    omit_comma: start.omit_comma,
                    split_return,
                    split_closure: start.split_closure,
                    first_comma: commas.depth,
                    layout: if vertical {
                        let parent_depth = lines.depth;
                        match kind {
                            ListKind::Generics {
                                owner: GenericOwner::Impl2021,
                                ..
                            } => lines.depth += 1,
                            ListKind::Types(group)
                                if group.close == b'>'
                                    && matches!(supertraits, Some((_, _, true)))
                                    && options.style_edition == crate::StyleEdition::E2021
                                    && !lists.last().is_some_and(|list| matches!(list.kind, ListKind::Types(_))) =>
                            {
                                // Style 2021 measures a single supertrait from the declaration.
                                lines.depth -= 1;
                            }
                            ListKind::Types(_) => {
                                let first_bound = where_wrap.is_some_and(|(_, _, inputs)| {
                                    inputs == Some(part.range.start)
                                        || bound.is_some_and(|(n, path)| {
                                            n.kind() == NodeKind::Where
                                                && inputs.is_some_and(|at| path.range().contains(&at))
                                        })
                                });
                                lines.depth = lines.type_depth.max(parent_depth + usize::from(first_bound));
                            }
                            _ => {}
                        }
                        // A record in a closure parameter aligns with the first column after the pipe.
                        let pattern_column = if kind == ListKind::Record {
                            closure_headers.last().map(|&(_, column, _)| column)
                        } else {
                            None
                        };
                        ListLayout::Vertical {
                            parent_depth,
                            pattern_column,
                            comment_column: None,
                            element_column: (lines.depth + 1) * 4,
                            alignment: 0,
                        }
                    } else {
                        ListLayout::Horizontal {
                            start: lines.bytes.len(),
                            first_dot: None,
                        }
                    },
                });
                if vertical {
                    lines.depth += 1;
                    lines.line();
                } else if record && !next.as_ref().is_some_and(|p| matches!(p.role, Role::RecordClose)) {
                    lines.space();
                }
                if let Some((text, line)) = comments {
                    lines.write(text);
                    // Move the closer before list wrapping can add a comma after a comment.
                    if line
                        || vertical
                        || matches!(kind, ListKind::Parameters { suffix, .. } if lines.column() + 1 + usize::from(suffix) > lim.max)
                    {
                        lines.line();
                    }
                    part.range.end = next.as_ref().expect("the first comment").range.start + text.len();
                    next = parts.read(lim)?;
                }
            }
            Role::RecordRest => {
                let list = lists
                    .last_mut()
                    .filter(|list| list.kind == ListKind::Record)
                    .ok_or_else(|| part.range.clone())?;
                list.omit_comma = true;
                lines.write(part.text);
            }
            Role::ElementComma(_) | Role::RecordComma | Role::ParametersComma => {
                // Move a trailing note with its parameter when the list becomes horizontal.
                if matches!(part.role, Role::ParametersComma)
                    && lists
                        .last()
                        .is_some_and(|l| !l.vertical() && matches!(l.kind, ListKind::Parameters { .. }))
                    && let Some(note) = next
                        .as_ref()
                        .filter(|p| matches!(p.role, Role::Comment(Kind::BlockComment(Doc::None))))
                    && part.shares_line(note, source)
                    && let rest = &source[note.range.end..]
                    && (rest.trim_ascii_start().starts_with(b")")
                        || rest.iter().find(|b| !matches!(b, b' ' | b'\t' | b'\r')) == Some(&b'\n'))
                {
                    lines.space();
                    lines.write(note.text);
                    next = parts.read(lim)?;
                }
                if !next.as_ref().is_some_and(|p| {
                    matches!(
                        p.role,
                        Role::CallClose
                            | Role::TupleClose
                            | Role::RecordClose
                            | Role::ParametersClose
                            | Role::ArrayClose
                    )
                }) {
                    let call = lists.last_mut().ok_or_else(|| part.range.clone())?;
                    let final_note = call.kind.call()
                        && call.kind.packed()
                        && next.as_ref().is_some_and(|note| {
                            matches!(note.role, Role::Comment(Kind::BlockComment(Doc::None)))
                                && source[note.range.end..].trim_ascii_start().starts_with(b")")
                        });
                    call.omit_comma |= final_note;
                    match &mut call.layout {
                        ListLayout::Horizontal { .. } if final_note => lines.space(),
                        ListLayout::Vertical {
                            comment_column,
                            element_column,
                            alignment,
                            ..
                        } => {
                            lines.write(b",");
                            if part.has_trailing_comment(next.as_ref(), source) {
                                if *alignment == 0
                                    && (call.kind.packed()
                                        || matches!(call.kind, ListKind::Types(g) if g.close == b')'))
                                    && let Role::ElementComma(children) = &part.role
                                {
                                    let width = lines.printed_width(*element_column).saturating_sub(1);
                                    *alignment = comment_width(lim, children, source, width);
                                }
                            } else {
                                *comment_column = None;
                                *alignment = 0;
                                if call.kind.packed()
                                    && let Role::ElementComma(children) = &part.role
                                    && let Some(width) = packed_width(lim, children, source)
                                {
                                    lines.packed_separator(width);
                                    *element_column = lines.column();
                                } else {
                                    lines.line();
                                }
                            }
                        }
                        ListLayout::Horizontal { .. }
                            if matches!(call.kind, ListKind::TupleFields { .. } | ListKind::Variant)
                                && next.as_ref().is_some_and(|p| {
                                    matches!(p.role, Role::Comment(Kind::BlockComment(Doc::None)))
                                })
                                && matches!(&part.role, Role::ElementComma(rest) if matches!(
                                    rest.clone().find(|c| !matches!(c, Element::Token(Kind::Whitespace | Kind::BlockComment(Doc::None), _))),
                                    Some(Element::Token(Kind::Punct(b')' | b'}'), _))
                                )) => {}
                        ListLayout::Horizontal { .. } => {
                            commas.push(lines.bytes.len());
                            lines.write(b",");
                            lines.space();
                        }
                    }
                }
            }
            Role::CallClose | Role::TupleClose | Role::RecordClose | Role::ParametersClose | Role::ArrayClose => {
                let mut list = lists.pop().ok_or_else(|| part.range.clone())?;
                if field_type_end {
                    list.omit_comma = !previous.as_ref().is_some_and(|p| p.text == b",");
                }
                let split_return = list.split_return && next.as_ref().is_some_and(|p| p.text == b"-");
                let kind = list.kind;
                if !list.vertical()
                    && matches!(
                        kind,
                        ListKind::SingleArgument {
                            cast: CastLayout::Reused,
                            ..
                        }
                    )
                {
                    reused_cast = Some(lines.start);
                }
                if matches!(kind, ListKind::Types(g) if g.close == b']')
                    && options.style_edition == crate::StyleEdition::E2021
                {
                    slice_line = Some(lines.start);
                }
                // A block inside a vertical argument has its own line budget.
                let receiver_comma = chains.last().is_some_and(|chain| {
                    next.as_ref().is_some_and(|p| p.range.start == chain.first_dot)
                        && lists.last().is_some_and(|list| {
                            matches!(list.layout, ListLayout::Vertical { parent_depth, .. }
                            if parent_depth + 1 == lines.depth)
                        })
                });
                // A method after the enclosing calls starts on the next line. The receiver reserves its terminator.
                if matches!(
                    kind,
                    ListKind::Array {
                        elements: Elements::Multiple,
                        packed: false
                    }
                ) && let ListLayout::Horizontal { start, .. } = list.layout
                    && start >= lines.start
                    && let Some(chain) = chains.iter().rev().find(|c| part.range.end < c.first_dot)
                    && source[chain.span.end..].trim_ascii_start().starts_with(b";")
                    && let (closers, true) =
                        closing_punctuation(lim, &source[part.range.end..], false, lists.iter().rev())
                {
                    let room = lim.max.saturating_sub(start - lines.start + usize::from(closers) + 2);
                    list.argument_width = chains::line_width(room.min(lim.call));
                }
                list.close(
                    &mut lines,
                    next.as_ref().map_or(&[], |p| {
                        if arm_end == Some(part.range.end) {
                            b";"
                        } else if inserted_blocks.last().is_some_and(|&(end, _)| end == part.range.end) {
                            b""
                        } else if (list.kind.singleton()
                            || matches!(
                                list.kind,
                                ListKind::Record | ListKind::Array { .. } | ListKind::Tuple { .. }
                            ))
                            && matches!(p.text, b")" | b"]" | b",")
                            || list.kind == ListKind::Record && p.text == b"="
                        {
                            &source[p.range.start..]
                        } else {
                            p.text
                        }
                    }),
                    &lists,
                    &commas,
                    receiver_comma,
                    &mut list_scratch,
                );
                commas.truncate(list.first_comma);
                if let ListKind::Parameters {
                    result: Some(width), ..
                } = kind
                    && lines.column() + 4 + usize::from(width) > lim.max
                    && let Some(frame) = parts.stack.iter().rev().find(|f| f.body == Body::Function)
                {
                    return_bounds = type_width::ReturnBounds::read(
                        lim,
                        frame.node,
                        lines.depth * 4,
                        lines.column(),
                        options.style_edition == crate::StyleEdition::E2021,
                    );
                }
                if matches!(kind, ListKind::Parameters { result: Some(w), .. } if lines.depth * 4 + 3 + usize::from(w) <= lim.max)
                    && lines.bytes[lines.start..].trim_ascii_start() == b")"
                {
                    result_line = Some(lines.start);
                    result_indent = lines.depth * 4;
                }
                // Without a where clause, the return type reserves space for ` {` even on a declaration.
                let split_signature = matches!(kind, ListKind::Parameters { result: Some(width), where_clause: false, .. }
                    if !list.vertical() && lines.column() + b" -> ".len() + usize::from(width) + 2 > lim.max);
                if split_return || split_signature {
                    lines.line();
                    if split_return || options.style_edition == crate::StyleEdition::E2021 {
                        lines.bytes.spaces((lines.depth + 1) * 4);
                    }
                }
            }
            Role::Macro(node, item, layout) => {
                lines.directives = parts.directives.around();
                let macro_row = lines.start;
                let moved = part.text.contains(&b'\n') && lines.moved(source, part.range.start);
                if matches!(layout, macro_args::Layout::Skipped) {
                    let before = &source[..part.range.start];
                    let path = before.trim_ascii_end();
                    if path.ends_with(b"!") {
                        lines.raw(&before[path.len()..]);
                    }
                } else if part.text.starts_with(b"{") {
                    lines.space();
                }
                if matches!(layout, macro_args::Layout::Verbatim | macro_args::Layout::Skipped) {
                    lines.write(part.text);
                    kept_macro = true;
                } else if file
                    && matches!(layout, macro_args::Layout::Separate)
                    && lines.macro_closure(node, source, options)
                {
                    kept_macro = true;
                } else if matches!(layout, macro_args::Layout::Format(0))
                    && lists.last().is_some_and(|list| list.kind == ListKind::Record)
                    && statements.method.is_some()
                    && let Some((literal, first)) = macro_args::continued_string(node)
                {
                    let legacy = options.style_edition == crate::StyleEdition::E2021;
                    if (lines.depth + 1) * 4 + first + usize::from(legacy) > lim.max {
                        lines.write(part.text);
                        kept_macro = true;
                        if !legacy && let Some(statement) = statements.current.as_mut() {
                            statement.retain |= true;
                        }
                    } else {
                        lines.write(b"(");
                        lines.line();
                        lines.bytes.spaces((lines.depth + 1) * 4);
                        lines.raw(literal);
                        lines.line();
                        lines.write(b")");
                    }
                } else if part.text.starts_with(b"{") {
                    if matches!(layout, macro_args::Layout::CfgSelect)
                        && let Some(breaks) = crate::cfg_select::gaps(lim, node, lines.depth, options.style_edition)
                    {
                        let mut from = 0;
                        for (gap, indent) in breaks {
                            lines.write(&part.text[from..gap.start]);
                            match indent {
                                crate::cfg_select::Spacing::Line(level) => {
                                    lines.line();
                                    if level > 1 && blank_line(&part.text[gap.clone()]) {
                                        lines.raw(b"\n");
                                    }
                                    lines.bytes.spaces((lines.depth + level) * 4);
                                }
                                crate::cfg_select::Spacing::Space => lines.space(),
                                crate::cfg_select::Spacing::Tight => {}
                            }
                            from = gap.end;
                        }
                        lines.write(&part.text[from..]);
                    } else if !lines.indented_macro(node)
                        && !item
                        && statements.method.is_some()
                        && let Some(statement) = statements.current.as_mut()
                    {
                        statement.retain |= true;
                    }
                    kept_macro = !item;
                } else {
                    if (lines.depth + 1) * 4 + part.text.len() > lim.max
                        && let Some(statement) = statements.current.as_mut()
                        && node.children().any(|child| {
                            matches!(child, Element::Token(Kind::Ident | Kind::RawIdent, r)
                                if (lines.depth + 1) * 4 + r.len() + 1 > lim.max && source[r.clone()].is_ascii())
                        })
                    {
                        // A standalone invocation ends before the statement's semicolon.
                        if let Some(Element::Node(expr)) = statement.scope.node.children().next()
                            && expr.range().end == node.range().end
                            && macro_args::call_group(expr).is_some()
                        {
                            statement.scope.node = expr;
                            statement.scope.end = expr.range().end;
                        }
                        statement.retain |= true;
                    }
                    // A closure or match arm block puts the enclosing punctuation on the next line.
                    let surrounding = match inserted_blocks.last() {
                        Some((end, InsertedBlock::Closure | InsertedBlock::Arm { semicolon: false })) => {
                            &source[..*end]
                        }
                        _ => source,
                    };
                    let at = lines.bytes.len();
                    let row = lines.start;
                    kept_macro = write_macro_group(
                        &mut lines,
                        node,
                        &lists,
                        surrounding,
                        layout,
                        bodies.last() == Some(&Body::Match),
                        chains.last(),
                        file,
                    )?;
                    // A method cannot shorten an interior line of an opaque macro in its receiver or arguments.
                    if lines.start > at
                        && lines.start - at > lim.max
                        && (kept_macro && statements.method.is_some()
                            || chains.last().is_some_and(|chain| part.range.end <= chain.first_dot)
                            || next
                                .as_ref()
                                .is_some_and(|p| p.text == b"." && matches!(p.role, Role::Postfix(_))))
                        && let Some(statement) = statements.current.as_mut()
                    {
                        statement.retain |= lines.bytes[at..lines.start]
                            .split(|&b| b == b'\n')
                            .skip(1)
                            .any(|row| row.len() > lim.max && chains::row_width(row) > lim.max);
                    }
                    // A single opaque receiver has to fit even after moving below the binding.
                    if kept_macro
                        && row == lines.start
                        && lists.is_empty()
                        && lines.column() > lim.max
                        && next
                            .as_ref()
                            .is_some_and(|p| p.text == b"." && matches!(p.role, Role::Postfix(_)))
                        && let Some(statement) = statements.current.as_mut()
                        && let Some(expr) = statement.scope.node.child_nodes().last()
                        && expr.range().start <= part.range.start
                        && source[expr.range().start..part.range.end].is_ascii()
                        && (lines.depth + 1) * 4 + part.range.end - expr.range().start > lim.max
                    {
                        statement.retain |= true;
                    }
                    // An unrelated comma can prevent edits to an attributed item. Save a change of
                    // argument line only when the original invocation starts in the same column.
                    if scope.is_some()
                        && matches!(layout, macro_args::Layout::Assertion)
                        && part.text.contains(&b'\n')
                        && let prefix = &lines.bytes[row..at]
                        && source[..part.range.start]
                            .strip_suffix(prefix)
                            .is_some_and(|before| before.ends_with(b"\n"))
                        && let argument = &lines.bytes[at..]
                        && part.text.starts_with(b"(\n") != argument.starts_with(b"(\n")
                        && matches!(
                            macro_input::compare(node, source, argument, parts.edition),
                            macro_input::Edit::Keep
                        )
                    {
                        assertions.push((node.range(), argument.to_vec()));
                    }
                }
                // Match arms can keep the macro without restoring the entire match.
                if kept_macro
                    && options.style_edition == crate::StyleEdition::E2021
                    && bodies.last() != Some(&Body::Match)
                    && lists
                        .last()
                        .is_some_and(|list| list.vertical() && matches!(list.kind, ListKind::Arguments { .. }))
                    && !macro_args::literals_fit(lim, node, (lines.depth + 1) * 4 - 1, options.style_edition)
                    && let Some(statement) = statements.current.as_mut()
                {
                    statement.retain |= true;
                }
                // An opaque literal cannot move a row that exceeds the width even after a break.
                if part.text.len() + (lines.depth + 1) * 4 >= lim.max
                    && (kept_macro || !part.text.contains(&b'\n'))
                    && let Some(statement) = statements.current.as_mut()
                    && (next
                        .as_ref()
                        .is_some_and(|p| matches!(p.role, Role::Postfix(_)) && p.text == b".")
                        || part.text.starts_with(b"{") && !lists.is_empty())
                    && node.tokens().any(|(kind, r)| {
                        let text = &source[r];
                        matches!(kind, Kind::Literal(_))
                            && text.split(|&b| b == b'\n').enumerate().any(|(i, row)| {
                                let prefix = if i == 0 {
                                    (lines.depth + 1) * 4 + usize::from(row.len() == text.len())
                                } else {
                                    0
                                };
                                chains::token_width(row).is_some_and(|w| prefix + w > lim.max)
                            })
                    })
                {
                    // The method takes its own line after the macro, as in the second pass of rustfmt.
                    statement.retain.layout();
                }
                // A closure cannot move the tokens of an opaque macro to a shorter line.
                if kept_macro
                    && statements.method.is_some()
                    && lines.column() > lim.max
                    && part.text.is_ascii()
                    && !part.text.contains(&b'\n')
                    && lists
                        .iter()
                        .any(|list| matches!(list.kind, ListKind::ClosureArgument(_)))
                    && let Some(statement) = statements.current.as_mut()
                {
                    statement.retain |= true;
                }
                // The rows of a group that is the whole body of a placed arm move with the arm when they fit.
                let follows = placed_arm == Some(part.range.end) && !(moved && lines.bytes.ends_with(part.text));
                if kept_macro
                    && bodies.last() == Some(&Body::Match)
                    && !follows
                    && let Some(statement) = statements.current.as_mut()
                {
                    // The legacy arm layout must also fit the retained macro on a continuation line.
                    let mut rows = part.text.split(|&b| b == b'\n');
                    let first = rows.next().expect("macro delimiter");
                    statement.retain |=
                        first.trim_ascii_end().len() > 1 || rows.any(|row| row.is_ascii() && row.len() > lim.max);
                }
                if lines.start != macro_row {
                    macro_rows = Some(part.range.end);
                }
                if (item
                    || part.text.starts_with(b"{")
                        && (parts.statement.is_some()
                            || statements
                                .current
                                .as_ref()
                                .is_some_and(|s| s.scope.end == part.range.end)))
                    && next.as_ref().is_none_or(|p| p.text != b";")
                {
                    lines.end_line(part.has_trailing_comment(next.as_ref(), source));
                }
            }
            Role::Import(_, group) => {
                let external = matches!(group, ImportKind::ExternCrate);
                let mut single = None;
                while let Role::Import(node, kind) = part.role {
                    let import = Import::read(node, source, parts.edition, options.style_edition, kind)?;
                    part.role = Role::ProtectedItem;
                    let comment = if next.as_ref().is_some_and(|p| {
                        matches!(
                            p.role,
                            Role::Comment(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None))
                        ) && !p.text.contains(&b'\n')
                            && part.shares_line(p, source)
                    }) {
                        part = next.take().expect("the following part is the import comment");
                        next = parts.read(lim)?;
                        // Style 2021 aligns the following line comments with the first one. They end the group.
                        if options.style_edition == crate::StyleEdition::E2021 {
                            parts.group_comments(lim, &mut part, &mut next, false, false, false)?;
                        }
                        Some(source[part.range.clone()].trim_ascii_end())
                    } else {
                        None
                    };
                    let more = comment.is_none_or(|c| !c.contains(&b'\n')) && next.as_ref().is_some_and(|p| {
                        matches!(p.role, Role::Import(_, kind) if matches!(kind, ImportKind::ExternCrate) == external)
                            && !blank_line(&source[part.range.end..p.range.start])
                    });
                    if !more && imports.is_empty() {
                        single = Some((import, comment));
                        break;
                    }
                    imports.push((import, comment));
                    if !more {
                        break;
                    }
                    part = next.take().expect("the following part is an import");
                    next = parts.read(lim)?;
                }
                // Keep an attached multiline comment with its import when sorting preserves that position.
                let trailing = next.as_ref().is_some_and(|p| {
                    matches!(p.role, Role::Comment(Kind::BlockComment(Doc::None))) && part.shares_line(p, source)
                }) && imports.last().is_none_or(|(last, _)| {
                    imports
                        .iter()
                        .all(|(i, _)| !i.order(last, options.style_edition, group).is_gt())
                });
                let count = imports.len() + usize::from(single.is_some());
                imports.sort_by(|(a, _), (b, _)| a.order(b, options.style_edition, group));
                lines.line();
                for (i, (import, comment)) in single.into_iter().chain(imports.drain(..)).enumerate() {
                    for prefix in import.prefix() {
                        if prefix.kind() == NodeKind::Visibility {
                            lines.write(prefix.text());
                            lines.space();
                        } else {
                            lines.attribute(prefix, false, false);
                            lines.line();
                        }
                    }
                    lines.write(if external { b"extern crate " } else { b"use " });
                    import.write_path(lim, &mut lines.bytes, lines.depth);
                    // A comment after a multiline path aligns with its last row.
                    if let Some(at) = lines.bytes[lines.start..].iter().rposition(|&b| b == b'\n') {
                        lines.start += at + 1;
                    }
                    if let Some(comment) = comment {
                        lines.bytes.push(b' ');
                        let column = lines.printed_width(0);
                        for (row, text) in comment.split(|&b| b == b'\n').enumerate() {
                            if row != 0 {
                                lines.bytes.push(b'\n');
                                lines.bytes.spaces(column);
                            }
                            lines.bytes.extend_from_slice(text.trim_ascii());
                        }
                    }
                    let empty_statement =
                        external && comment.is_none() && next.as_ref().is_some_and(|p| p.text == b";");
                    if (trailing || empty_statement) && i + 1 == count {
                        if let Some(at) = lines.bytes[lines.start..].iter().rposition(|&b| b == b'\n') {
                            lines.start += at + 1;
                        }
                    } else {
                        lines.bytes.push(b'\n');
                        lines.start = lines.bytes.len();
                    }
                }
            }
            Role::ArmComments { line } => {
                lines.arm_comments(part.text, line);
                part.text = b"}";
                part.role = Role::Brace(Body::MatchArm);
                if next_is_item(&part, next.as_ref(), &headers, bodies.last().copied()) {
                    lines.end_line(part.has_trailing_comment(next.as_ref(), source));
                }
            }
            Role::Brace(Body::MatchArm) if part.text == b"}" && bodies.last() == Some(&Body::ArmTail) => {
                bodies.pop();
                lines.write(b",");
                if !next.as_ref().is_some_and(|p| matches!(p.role, Role::ArmComma { .. })) {
                    lines.end_line(part.has_trailing_comment(next.as_ref(), source));
                }
            }
            Role::Brace(body @ Body::ClosureTail { width, .. })
                if part.text == b"{"
                    && !List::record_block(&lists)
                    && !next.as_ref().is_some_and(|p| {
                        p.text == b"}"
                            || p.text == b"if"
                                && !lists.last().is_some_and(|l| {
                                    matches!(l.kind, ListKind::ClosureArgument(_))
                                        || !l.vertical()
                                            && matches!(l.kind, ListKind::Arguments { .. } | ListKind::Tuple { .. })
                                })
                    })
                    && !(keep_closure_block == Some(part.range.start)
                        && next.as_ref().is_some_and(|p| matches!(p.text, b"match" | b"loop")))
                    && match lists.last() {
                        Some(list) if list.match_block(&lines) && next.as_ref().is_some_and(|p| p.text == b"match") => {
                            false
                        }
                        Some(list)
                            if !list.vertical()
                                && matches!(list.kind, ListKind::ClosureArgument(_))
                                && next.as_ref().is_some_and(|p| p.text == b"match") =>
                        {
                            true
                        }
                        Some(list)
                            if list.vertical()
                                && matches!(list.kind, ListKind::ClosureArgument(Some(h)) if h.fixed_width != 0) =>
                        {
                            true
                        }
                        Some(list)
                            if list.vertical()
                                && matches!(list.kind, ListKind::ClosureArgument(head) if !head.is_some_and(|h| h.call)) =>
                        {
                            next.as_ref().is_some_and(|p| matches!(p.text, b"match" | b"loop"))
                                && usize::from(width) + lines.column() <= lim.max
                        }
                        _ => {
                            let (suffix, chained) = closure_end;
                            usize::from(width) + usize::from(suffix) + statements.chain_suffix(chained, &lines)
                                <= inline_room(&lines, &lists, suffix)
                        }
                    } =>
            {
                bodies.push(body);
            }
            Role::Brace(Body::ClosureTail { .. })
                if part.text == b"}" && matches!(bodies.last(), Some(Body::ClosureTail { .. })) =>
            {
                bodies.pop();
            }
            Role::Brace(body) if part.text == b"{" => {
                let empty = next.as_ref().is_some_and(|n| n.text == b"}");
                let retained = body == Body::FunctionBlock
                    && previous
                        .as_ref()
                        .is_some_and(|p| matches!(p.role, Role::OriginalSignature));
                if matches!(body, Body::Fields | Body::EmptyFields)
                    && lines.bytes[lines.start..].trim_ascii_start().len() + 2 + usize::from(empty) > lim.max
                    || body == Body::Trait
                        && (lines.column() + 2 > lim.max
                            || lines.bytes[lines.start..].trim_ascii_start().starts_with(b">"))
                    || body == Body::FunctionBlock
                        && !retained
                        && (lines.column() + 2 > lim.max
                            || result_line == Some(lines.start) && lines.column() + result_indent + 2 > lim.max)
                {
                    lines.line();
                } else if !retained
                    && !previous.as_ref().is_some_and(|p| {
                        matches!(p.text, b"(" | b"[")
                            || matches!(p.role, Role::GroupComment(_) | Role::Prefix)
                            || p.text == b"<" && matches!(p.role, Role::ListOpen(_, _) | Role::Generic)
                    })
                {
                    lines.space();
                }
                if retained {
                    lines.raw(b"{");
                } else {
                    lines.write(b"{");
                }
                if body == Body::EmptyFields
                    && let Some(comment) = next.as_ref()
                    && matches!(comment.role, Role::Comment(Kind::BlockComment(Doc::None)))
                    && let Some(frame) = parts.stack.last()
                    && let Some(close) = frame.field_end(true)
                    && let rest = source[comment.range.start..close].trim_ascii_end()
                    && !rest.contains(&b'\n')
                {
                    lines.write(rest);
                    while next.as_ref().is_some_and(|p| matches!(p.role, Role::Comment(_))) {
                        next = parts.read(lim)?;
                    }
                }
                // A comment group can share the opening line. Any statement moves it into the body.
                let lone_comment = next.as_ref().filter(|p| {
                    matches!(body, Body::Block | Body::Module | Body::FunctionBlock)
                        && matches!(
                            p.role,
                            Role::Comment(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None))
                        )
                        && (part.shares_line(p, source)
                            || control_open && matches!(p.role, Role::Comment(Kind::BlockComment(_))))
                        && !p.text.contains(&b'\n')
                        && (source[p.range.end..].trim_ascii_start().starts_with(b"}")
                            || matches!(p.role, Role::Comment(Kind::LineComment(_)))
                                && parts.stack.last().is_some_and(|f| {
                                    f.node.kind() == NodeKind::Block && block_comments(f.node).is_some()
                                }))
                });
                if next.as_ref().is_some_and(|n| n.text == b"}") {
                    let after_where = previous.as_ref().is_some_and(|p| matches!(p.role, Role::WhereEnd));
                    let split = if let Some((end, used)) = &mut empty_impl_where
                        && after_where
                        && previous.as_ref().is_some_and(|p| p.range.start == *end)
                    {
                        // The header budget excludes indentation and both braces. Keep it through the closing brace.
                        *end = next.as_ref().expect("closing brace").range.start;
                        *used > lim.max
                    } else {
                        after_where && body != Body::EmptyFields
                            || split_empty
                            || body == Body::IfBranch
                            || body == Body::MatchArm && lines.column() >= lim.max
                            || ends_supertraits
                            || body == Body::EmptyFields && lines.column() + 1 > lim.max
                            || matches!(body, Body::Impl | Body::Trait)
                                && lines.bytes[lines.start..].trim_ascii_start() == b"{"
                            || body == Body::FunctionBlock && {
                                let tail = lines.bytes[lines.start..].trim_ascii_start();
                                tail.starts_with(b")")
                                    || tail.starts_with(b">()")
                                    || tail.starts_with(b"-> ")
                                    || return_bounds.is_some_and(|c| {
                                        c.split_bounds && previous.as_ref().is_some_and(|p| p.range.end == c.end)
                                    })
                                    || tail == b"> {"
                                    || tail == b"where {"
                                    || tail == b"{"
                                    || lines.column() + 1 > lim.max
                            }
                    };
                    if split {
                        lines.line();
                    }
                    lines.write(b"}");
                    part = next.take().expect("closing brace");
                    next = parts.read(lim)?;
                    if next_is_item(&part, next.as_ref(), &headers, bodies.last().copied()) {
                        lines.end_line(part.has_trailing_comment(next.as_ref(), source));
                    }
                } else if let Body::LetElse(width) = body
                    && previous.as_ref().is_some_and(|p| p.text == b"else")
                    && {
                        let row = lines.bytes[lines.start..].trim_ascii_start();
                        let tail = usize::from(width) + b"  };".len();
                        (row.starts_with(b"let ") || row.starts_with(b"super let "))
                            && row.len() + tail <= lim.single
                            && lines.column() + tail <= lim.max
                    }
                {
                    bodies.push(body);
                    lines.space();
                } else if part.range.start < inline_if_end
                    || control_open
                        && lone_comment.is_some_and(|p| {
                            matches!(p.role, Role::Comment(Kind::BlockComment(_)))
                                && lines.column() + p.text.len() + 3 <= lim.max
                        })
                    || matches!(body, Body::InlineTail { width, suffix, chained } if usize::from(width) + 3 + statements.chain_suffix(chained, &lines) <= inline_room(&lines, &lists, suffix))
                {
                    bodies.push(Body::InlineTail {
                        width: 0,
                        suffix: 0,
                        chained: false,
                    });
                    lines.space();
                } else {
                    bodies.push(
                        if matches!(
                            body,
                            Body::InlineTail { .. } | Body::ClosureTail { .. } | Body::LetElse(_)
                        ) {
                            Body::Block
                        } else {
                            body
                        },
                    );
                    lines.depth += 1;
                    lines.end_line(
                        lone_comment.is_some()
                            || body == Body::ArmComments && part.has_trailing_comment(next.as_ref(), source),
                    );
                }
            }
            Role::Brace(_) if part.text == b"}" => {
                let body = bodies.pop();
                if matches!(body, Some(Body::MatchArm | Body::ArmComments)) {
                    part.role = Role::Brace(Body::MatchArm);
                }
                if scope.is_none() && needs_body_comma(body, previous.as_ref()) {
                    lines.write(b",");
                }
                if matches!(body, Some(Body::InlineTail { .. } | Body::LetElse(_))) {
                    lines.space();
                } else {
                    lines.line();
                    lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
                }
                lines.write(b"}");
                if next_is_item(&part, next.as_ref(), &headers, bodies.last().copied()) {
                    lines.end_line(part.has_trailing_comment(next.as_ref(), source));
                }
            }
            Role::Comment(_) => {
                for _ in 0..tries {
                    lines.write(b"?");
                }
                let block = previous.as_ref().is_some_and(Part::closes_arm);
                let body = bodies.last().copied();
                parts.group_comments(
                    lim,
                    &mut part,
                    &mut next,
                    block
                        || condition_note
                        || commented_arm.is_some()
                        || previous.as_ref().is_some_and(|p| {
                            p.binding_prefix() || p.text == b"=" && matches!(p.role, Role::ValueAfter(_, _))
                        }),
                    body == Some(Body::ArmComments),
                    call_end,
                )?;
                if call_end && next.as_ref().is_some_and(|p| matches!(p.role, Role::ElementComma(_))) {
                    next = parts.read(lim)?;
                }
                if condition_note
                    && !part.text.contains(&b'\n')
                    && let Some(tail) = next.as_ref().filter(|p| {
                        matches!(p.role, Role::Comment(Kind::LineComment(Doc::None))) && part.shares_line(p, source)
                    })
                {
                    part.range.end = tail.range.end;
                    part.text = &source[part.range.clone()];
                    part.role = Role::Comment(Kind::LineComment(Doc::None));
                    next = parts.read(lim)?;
                }
                let between_keywords = condition_note && next.as_ref().is_some_and(|p| p.text == b"await");
                if condition_note && !between_keywords
                    || next.as_ref().is_some_and(|p| {
                        matches!(p.role, Role::Brace(Body::Block))
                            && p.range.start != try_header.0
                            && headers.last().is_some_and(|h| h.0 == p.range.start)
                    })
                {
                    lines.line();
                }
                // Set the continuation before the comment. An inline comment can also have more lines.
                let dot = parts.chain_comments.end;
                if parts.chain_comments.contains(&part.range.start)
                    && let Some(chain) = chains.last_mut().filter(|c| c.first_dot <= dot)
                    && parts
                        .stack
                        .last()
                        .is_some_and(|f| f.node.range().start == chain.span.start)
                    && matches!(chain.indent, ChainIndent::KeepFirst | ChainIndent::Pending)
                {
                    // A comment after a multiline first method shares the indentation of the closing row.
                    if lines.bytes[lines.start..].trim_ascii() == b")" && chain.first_dot < dot
                        || chain.first_dot == dot
                            && chain.root_line.take().is_some_and(|start| {
                                // A closing brace can end the line before a separate comment.
                                start != lines.start
                                    && lines
                                        .bytes
                                        .get(start..)
                                        .is_some_and(|rows| rows.trim_ascii_end().contains(&b'\n'))
                            })
                    {
                        chain.indent = ChainIndent::Aligned;
                    } else {
                        lines.depth += 1;
                        chain.indent = ChainIndent::Continuation;
                    }
                }
                let trailing = previous
                    .as_ref()
                    .is_some_and(|p| p.text != b"," && p.shares_line(&part, source));
                let comma = if let Some(separator) = next.as_mut()
                    && matches!(separator.role, Role::ArmComma { .. })
                {
                    let attached = trailing && !part.shares_line(separator, source);
                    if block {
                        // A trailing comment stays beside the brace. A separate comment keeps its comma.
                        separator.role = Role::ArmComma { after_block: attached };
                        if !attached {
                            lines.line();
                        }
                    }
                    attached && !block && !matches!(separator.role, Role::ArmComma { after_block: true })
                } else {
                    next.as_ref().is_some_and(|p| match p.role {
                        Role::ElementComma(_) | Role::ParametersComma | Role::RecordComma => {
                            lists.last().is_some_and(|list| list.vertical() && !list.omit_comma)
                        }
                        Role::Punct(b',') => body == Some(Body::Fields),
                        _ => false,
                    }) && (parameter_note
                        || trailing
                            && (matches!(part.role, Role::Comment(Kind::LineComment(Doc::None)))
                                || next.as_ref().is_some_and(|p| matches!(p.role, Role::RecordComma))))
                };
                let moved = if comma {
                    lines.write(b",");
                    let separator = next.take();
                    next = parts.read(lim)?;
                    separator
                } else {
                    None
                };
                write_comment(
                    &mut lines,
                    &part,
                    previous.as_ref(),
                    next.as_ref().filter(|p| {
                        (!condition_note || between_keywords && !part.text.contains(&b'\n'))
                            && !matches!(moved.as_ref().map(|s| &s.role), Some(Role::RecordComma))
                            && !continuations
                                .last()
                                .is_some_and(|(span, _)| span.start == p.range.start)
                    }),
                    body,
                    lists.last_mut(),
                    parts,
                )?;
                if condition_note && let Some((_, start, _)) = headers.last_mut() {
                    // A comment before the condition does not split the condition itself.
                    *start = lines.start;
                }
                if let Some(separator) = moved {
                    part.range.end = separator.range.end;
                }
                if let Some(tail) =
                    commented_arm.take_if(|n| next.as_ref().is_none_or(|p| p.range.start >= n.range().start))
                    && (matches!(
                        tail.kind(),
                        NodeKind::Literal
                            | NodeKind::Path
                            | NodeKind::Postfix
                            | NodeKind::Aggregate
                            | NodeKind::Binary
                            | NodeKind::Prefix
                    ) || tail.kind() == NodeKind::Expression && matches!(item_head(tail, source), b"match" | b"if")
                        || is_jump(tail, source))
                {
                    lines.line();
                    lines.write(b"{");
                    lines.line();
                    lines.depth += 1;
                    let semicolon = options.style_edition == crate::StyleEdition::E2024 && is_jump(tail, source);
                    inserted_blocks.push((tail.range().end, InsertedBlock::Arm { semicolon }));
                }
            }
            _ => {
                if let Role::Postfix(receiver) = part.role
                    && part.text == b"."
                {
                    // A method starts a row after a receiver that takes more than one row. The last row of a macro
                    // call can end in a literal.
                    let closes_block = !lines.at_start()
                        && previous.as_ref().is_some_and(|p| {
                            (matches!(
                                p.role,
                                Role::CallClose
                                    | Role::ArrayClose
                                    | Role::RecordClose
                                    | Role::Brace(_)
                                    | Role::Macro(..)
                            ) || p.text == b"?")
                                && lines.bytes[lines.start..]
                                    .trim_ascii_start()
                                    .iter()
                                    .all(|b| matches!(b, b')' | b']' | b'}' | b'?'))
                                || matches!(p.role, Role::Macro(..)) && macro_rows == Some(p.range.end)
                        });
                    if closes_block {
                        lines.line();
                    }
                    // After parentheses that span rows, each method starts a row: at the indentation of the
                    // parentheses when rustfmt reads them as a block (`is_block_expr`), one level deeper otherwise.
                    if !closes_block
                        && chains.last().is_none_or(|c| c.span.start != receiver.range().start)
                        && let Some(Element::Node(base)) = receiver.children().next()
                        && let Some(inner) = chains::grouped_operand(base)
                        && previous.as_ref().is_some_and(|p| p.range.end == base.range().end)
                        && (split_end == Some(inner.range().end)
                            || lines.bytes[lines.start..]
                                .trim_ascii_start()
                                .iter()
                                .all(|b| matches!(b, b')' | b']' | b'}' | b'?')))
                    {
                        let span = (parts.stack.iter())
                            .filter(|f| {
                                f.node.kind() == NodeKind::Postfix && f.node.range().start == base.range().start
                            })
                            .map(|f| f.node.range())
                            .fold(receiver.range(), |a, b| if b.end > a.end { b } else { a });
                        chains.push(BrokenChain {
                            split_last: None,
                            span,
                            first_dot: part.range.start,
                            indent: if chains::block_expr(base) {
                                ChainIndent::Aligned
                            } else {
                                ChainIndent::Pending
                            },
                            assignment: false,
                            root_line: None,
                        });
                    }
                    if let Some(List {
                        layout: ListLayout::Horizontal { first_dot, .. },
                        ..
                    }) = lists.last_mut()
                    {
                        first_dot.get_or_insert(lines.bytes.len());
                    }
                    if let Some(chain) = chains
                        .last_mut()
                        .filter(|c| c.span.start == receiver.range().start && c.first_dot <= part.range.start)
                    {
                        if let Some(Element::Node(base)) = receiver.children().next() {
                            chain.align_returned_call(base, &mut lines)?;
                        }
                        if chain.first_dot == part.range.start
                            && chain.root_line.is_some_and(|start| start != lines.start)
                        {
                            chain.indent = ChainIndent::Aligned;
                        }
                        match chain.indent {
                            ChainIndent::Inline | ChainIndent::Pending | ChainIndent::KeepFirst if closes_block => {
                                chain.indent = ChainIndent::Aligned
                            }
                            ChainIndent::Inline => {}
                            // A short closing row of a method is not a second short receiver.
                            ChainIndent::KeepFirst
                                if lines.column() <= (lines.depth + 1) * 4
                                    && (chain.first_dot == part.range.start
                                        || previous.as_ref().is_none_or(|p| p.text != b")")) => {}
                            ChainIndent::Continuation | ChainIndent::Aligned => lines.line(),
                            ChainIndent::KeepFirst | ChainIndent::Pending => {
                                lines.line();
                                lines.depth += 1;
                                chain.indent = ChainIndent::Continuation;
                            }
                        }
                    }
                    // Style 2021 keeps a space between numeric fields even across comments and line breaks.
                    if after_index
                        && options.style_edition == crate::StyleEdition::E2021
                        && next.as_ref().is_some_and(|p| matches!(p.role, Role::TupleIndex))
                    {
                        if lines.at_start() {
                            lines.bytes.spaces(lines.depth * 4 + 1);
                        } else {
                            lines.space();
                        }
                    }
                }
                let pair = next.as_ref().filter(|p| {
                    part.range.end == p.range.start && matches!(p.role, Role::Punct(_) | Role::ArmArrow(_))
                });
                match (part.text, pair.map(|p| p.text)) {
                    (b":", Some(b":")) | (b"-", Some(b">")) | (b"=", Some(b">")) => {
                        let spaced = part.text != b":";
                        if matches!(part.role, Role::RootColon)
                            && previous
                                .as_ref()
                                .is_some_and(|p| matches!(p.role, Role::Word | Role::Punct(b')')))
                        {
                            lines.space();
                        }
                        let second = next.take().expect("second punctuation token");
                        // The arm cannot move a comment from the pattern or guard to the body.
                        if matches!(second.role, Role::ArmArrow(_))
                            && previous.as_ref().is_some_and(|p| matches!(p.role, Role::Comment(_)))
                            && let Some(statement) = statements.current.as_mut()
                        {
                            // Rustfmt returns the whole match unchanged. The layout keeps the comment before the arrow.
                            statement.retain.layout();
                        }
                        let block_guard = matches!(second.role, Role::ArmArrow(_))
                            && previous
                                .as_ref()
                                .is_some_and(|p| matches!(p.role, Role::Brace(_)) && p.text == b"}")
                            && lines.column() == lines.depth * 4 + 1;
                        let split_guard = guard_end
                            .take_if(|(end, _)| matches!(second.role, Role::ArmArrow(_)) && *end <= part.range.start);
                        if spaced {
                            lines.space();
                        }
                        lines.write(&source[part.range.start..second.range.end]);
                        part = second;
                        // The body, unless a comment follows the arrow or a macro reads the arm.
                        let arm = match part.role {
                            Role::ArmArrow(Some(tail))
                                if scope.is_none()
                                    && !matches!(parts.input, Input::MacroCall(_))
                                    && matches!(parts.next_child, Some(Element::Node(n)) if n.range() == tail.range()) =>
                            {
                                Some((tail, chains::arm_body(tail)))
                            }
                            _ => None,
                        };
                        next = parts.read(lim)?;
                        if matches!(split_guard, Some((_, true))) {
                            lines.depth -= 1;
                        }
                        // A multi-line guard puts a nonempty arm on its own line, even when the pattern stayed put.
                        let split_guard = split_guard.is_some()
                            || block_guard
                            || matches!(part.role, Role::ArmArrow(_))
                                && lines.column() + 1 + usize::from(slice_line != Some(lines.start)) > lim.max
                            || matches!(part.role, Role::ArmArrow(Some(tail)) if chains::attributed_tail(tail));
                        let side = arm.map_or(Side::Unsure, |(tail, body)| {
                            let used = lines.printed_width(0);
                            let braced = tail.kind() == NodeKind::Block;
                            if chains::arm_block(body) {
                                if split_guard { Side::Unsure } else { Side::Beside }
                            } else if !split_guard && chains::arm_fits(lim, body, used) {
                                Side::Beside
                            } else {
                                parts.arm_side(options, body, (used, lines.depth), split_guard, braced)
                            }
                        });
                        if let Some((tail, body)) = arm {
                            placed_arm = matches!(side, Side::Beside | Side::Below).then_some(tail.range().end);
                            if side == Side::Failed
                                && let Some(statement) = statements.current.as_mut()
                            {
                                statement.retain |= true;
                            }
                            // The body prints without its block. Its first token follows the arrow.
                            if side == Side::Beside && body.range() != tail.range() {
                                bodies.push(Body::ArmTail);
                                next = parts.read(lim)?;
                            }
                        }
                        if let Role::ArmArrow(Some(tail)) = part.role
                            && scope.is_none()
                            && next.as_ref().is_some_and(|p| matches!(p.role, Role::Comment(_)))
                        {
                            lines.line();
                            commented_arm = Some(tail);
                            if part.leads_empty_arm() {
                                lines.depth += 1;
                                continuations.push((tail.range(), false));
                            }
                        } else if side == Side::Below
                            && let Some((tail, body)) = arm
                            && tail.kind() != NodeKind::Block
                        {
                            if split_guard {
                                lines.line();
                            } else {
                                lines.space();
                            }
                            lines.write(b"{");
                            lines.line();
                            lines.depth += 1;
                            let semicolon =
                                options.style_edition == crate::StyleEdition::E2024 && is_jump(body, source);
                            inserted_blocks.push((tail.range().end, InsertedBlock::Arm { semicolon }));
                        } else if split_guard
                            && next.as_ref().is_some_and(|n| {
                                matches!(n.role, Role::ArmComments { .. })
                                    || matches!(n.role, Role::Brace(_))
                                        && n.text == b"{"
                                        && !source[n.range.end..].trim_ascii_start().starts_with(b"}")
                            })
                        {
                            lines.line();
                        } else if spaced {
                            lines.space();
                        }
                    }
                    _ => {
                        write_part(&mut lines, &part, previous.as_ref(), next.as_ref(), &bodies, source)?;
                        // Before a body brace the comments keep the clause indentation. Before `=` of a type alias
                        // they start the row.
                        if matches!(part.role, Role::WhereEnd)
                            && next.as_ref().is_some_and(|p| matches!(p.role, Role::Comment(_)))
                            && rsc_syntax::lex(&source[part.range.end..], lines.edition)
                                .find(|t| {
                                    !matches!(t.kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_))
                                })
                                .is_some_and(|t| t.kind == Kind::Punct(b'{'))
                        {
                            lines.depth += 1;
                            where_comments = true;
                        }
                    }
                }
            }
        }
        if lines.at_start()
            && let Some(List {
                layout:
                    ListLayout::Vertical {
                        pattern_column: Some(column),
                        ..
                    },
                ..
            }) = lists.last()
            && !next.as_ref().is_some_and(|p| matches!(p.role, Role::RecordClose))
        {
            lines.bytes.spaces(column + 4);
        }
        if matches!(part.role, Role::Attribute { .. })
            && lines.at_start()
            && let Some(&(_, column, _)) = closure_headers.last()
        {
            lines.bytes.spaces(column);
        }
        while let Some(chain) = chains.pop_if(|c| next.as_ref().is_none_or(|n| n.range.start >= c.span.end)) {
            if matches!(chain.indent, ChainIndent::Continuation | ChainIndent::Aligned) {
                split_end = Some(chain.span.end);
            }
            let extra = usize::from(chain.indent == ChainIndent::Continuation) + usize::from(chain.assignment);
            lines.depth = lines.depth.checked_sub(extra).ok_or_else(|| part.range.clone())?;
        }
        while continuations
            .pop_if(|(group, _)| next.as_ref().is_none_or(|n| n.range.start >= group.end))
            .is_some()
        {
            lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
        }
        while let Some((_, kind)) = inserted_blocks.pop_if(|(end, _)| part.range.end >= *end) {
            if matches!(kind, InsertedBlock::Arm { semicolon: true }) {
                lines.write(b";");
            }
            lines.line();
            lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
            lines.write(b"}");
            if matches!(kind, InsertedBlock::Arm { .. }) {
                // The last arm can omit its source comma. The match must still see the closing brace.
                part.text = b"}";
                part.role = Role::Brace(Body::MatchArm);
                if let Some(Part {
                    role: Role::ArmComma { after_block },
                    ..
                }) = &mut next
                {
                    *after_block = true;
                }
            }
        }
        let restored = statements.finish(
            next.as_ref().map_or(usize::MAX, |n| n.range.start),
            &mut lines,
            source,
            scope.as_ref().map(|s| s.node.range()),
            free_derive,
            parts.trial.as_mut(),
        );
        if scope
            .as_ref()
            .is_some_and(|s| next.as_ref().is_none_or(|p| p.range.start >= s.end))
            && let Some(finished) = scope.take()
        {
            if parts.observed.is_some_and(|n| n.range().end == finished.end) {
                parts.observed = None;
            }
            let partial = core::mem::take(&mut statements.tokens);
            if !restored
                .as_ref()
                .is_some_and(|r| r.start <= finished.node.range().start && finished.end <= r.end)
            {
                // The macro can require an original line that exceeds the layout budget.
                kept_macro |=
                    finished.check_macro(&mut lines, source, parts.edition, &assertions, partial, free_derive);
            }
            assertions.clear();
        }
        if restored.is_none()
            && !kept_macro
            && !previous.as_ref().is_some_and(|p| {
                matches!(p.role, Role::ValueAfter(n, _) if n.kind() == NodeKind::Literal && n.range() == part.range)
            })
            && !matches!(part.role, Role::OriginalExpression | Role::OriginalSignature | Role::ProtectedItem | Role::SkippedItem(_))
            && lists.is_empty()
            && lines.bytes.len() - lines.start > lim.max
            // Style 2021 joins a slice pattern before it chooses a line for the arm body or initializer.
            && !(slice_line == Some(lines.start) && matches!(part.role, Role::ArrayClose | Role::ArmArrow(_)))
            && lines.printed_width(0) > if result_line == Some(lines.start)
                || part.text == b":" && next.as_ref().is_some_and(|p| p.text == b"<") { lim.max + 2 } else if reused_cast == Some(lines.start) { lim.max + 1 } else { lim.max }
            // A trailing comment delays the newline. The semicolon still ends the statement.
            && !(part.text == b";" && part.has_trailing_comment(next.as_ref(), source))
            && !statements.current.iter().chain(statements.enclosing.iter()).any(|s| s.retain.set || s.keep)
            && !empty_impl_where.is_some_and(|(end, used)| used <= lim.max && part.range.start <= end)
        {
            let final_bound = matches!(part.role, Role::ReturnBound)
                || return_bounds.is_some_and(|c| c.split_bounds && part.range.end <= c.flat_end)
                || matches!(part.role, Role::ParametersClose)
                    && (return_bounds.is_some_and(|c| part.range.end <= c.end)
                        || part.range.end == flat_bound_end && next.as_ref().is_some_and(|p| matches!(p.role, Role::AssociatedBound(_)))
                        || part.text == b">" && next.as_ref().is_some_and(|p| matches!(p.text, b":" | b"(")))
                || matches!(part.role, Role::Word)
                    && previous.as_ref().is_some_and(|p| matches!(p.role, Role::ReturnBound));
            let field_header = matches!(part.role, Role::Word)
                && next
                    .as_ref()
                    .is_some_and(|p| matches!(p.role, Role::Brace(Body::Fields | Body::EmptyFields)) && p.text == b"{");
            let function_name = previous.as_ref().is_some_and(|p| p.text == b"fn")
                && next.as_ref().is_some_and(|p| p.text == b"<" || matches!(p.role, Role::EmptyCall(_, true) | Role::ListOpen(ListKind::Parameters { .. }, _)));
            // A bare closure parameter cannot split before its comma.
            if matches!(part.role, Role::Word)
                && previous.as_ref().is_some_and(|p| matches!(p.role, Role::OpenPipe(_) | Role::ClosureComma(_)))
                && let Some(Role::ClosureComma(id)) = next.as_ref().map(|p| &p.role)
                && closure_headers.last().is_some_and(|(start, ..)| start == id)
            {
                binding_name = true;
            }
            // An indivisible string can exceed the line limit. The older style keeps the original match.
            if matches!(part.role, Role::Word)
                && (part.text.starts_with(b"\"") || lines.depth * 4 >= lim.max)
                && (next.as_ref().is_some_and(|p| matches!(p.text, b"}" | b";" | b"." | b"|"))
                    || previous.as_ref().is_some_and(|p| matches!(p.role, Role::Alternative { .. })))
            {
                if (next.as_ref().is_some_and(|p| p.text == b".")
                    || options.style_edition == crate::StyleEdition::E2021
                        && (bodies.last() == Some(&Body::MatchArm)
                            || previous.as_ref().is_some_and(|p| matches!(p.role, Role::Alternative { .. }))))
                    && let Some(statement) = statements.current.as_mut()
                {
                    statement.retain |= true;
                }
            } else if !final_bound && !field_header && !function_name && !binding_name {
                // When no break fits, preserve this statement and continue with its siblings.
                // Item attributes and qualified names have no break inside the path.
                if let Some(statement) = statements.current.as_mut() {
                    statement.retain |= true;
                } else {
                    let row = &lines.bytes[lines.start..];
                    let path = part.text == b":" && row.ends_with(b"::")
                        || matches!(part.role, Role::Word)
                            && row.strip_suffix(part.text).is_some_and(|prefix| prefix.ends_with(b"::"));
                    if !path && !matches!(part.role, Role::Attribute { .. })
                        && !parts.stack.iter().any(|f| f.body == Body::TypeAlias)
                    {
                        return Err(part.range);
                    }
                }
            }
        }
        if lines.start != line_start {
            last_line_break = part.range.start;
        }
        if !matches!(part.role, Role::Comment(_)) {
            after_index = matches!(part.role, Role::TupleIndex);
        }
        previous = Some(part);
        current = next;
    }
    lines.line();
    if lines.bytes.is_empty() {
        lines.bytes.push(b'\n');
    }
    Ok(lines.bytes.finish(source))
}

fn write_comment(
    lines: &mut Lines<'_>,
    part: &Part<'_>,
    previous: Option<&Part<'_>>,
    next: Option<&Part<'_>>,
    body: Option<Body>,
    list: Option<&mut List>,
    parts: &Parts<'_>,
) -> LayoutResult<()> {
    let lim = lines.lim;
    let source = parts.source;
    let closing_body = next.is_some_and(|p| matches!(p.role, Role::Brace(_)) && p.text == b"}");
    let closing_list = list.as_deref().filter(|list| {
        list.vertical()
            && next.is_some_and(|p| {
                matches!(
                    p.role,
                    Role::RecordClose | Role::ArrayClose | Role::CallClose | Role::TupleClose | Role::ParametersClose
                )
            })
    });
    let parameters = list
        .as_deref()
        .is_some_and(|l| matches!(l.kind, ListKind::Parameters { .. }));
    let flat_declaration = list
        .as_deref()
        .is_some_and(|l| (parameters || l.kind == ListKind::Variant) && !l.vertical());
    let variant_comma = flat_declaration
        && !parameters
        && next.is_some_and(|p| p.text == b"}")
        && list.as_deref().is_some_and(|l| {
            matches!(l.layout, ListLayout::Horizontal { start, .. }
            if lines.bytes.len() - start + part.text.len() + 5 > lim.variant)
        });
    let field_note = !flat_declaration
        && body == Some(Body::Fields)
        && needs_body_comma(body, previous)
        && (closing_body
            || next.is_some_and(|n| matches!(n.role, Role::Comment(_)))
                && parts.stack.last().is_some_and(|frame| frame.field_end(false).is_some()));
    let insert_comma = lines.bytes.last() != Some(&b',')
        && (field_note
            || variant_comma
            || closing_body && needs_body_comma(body, previous)
            || closing_list.is_some_and(List::trailing_comma)
                && !lines.at_start()
                && previous.is_some_and(|p| p.text != b"," && !matches!(p.role, Role::Comment(_))));
    if insert_comma {
        lines.write(b",");
    }
    let tuple_fields = list
        .as_deref()
        .is_some_and(|l| matches!(l.kind, ListKind::TupleFields { .. }));
    let generic = list
        .as_deref()
        .is_some_and(|l| matches!(l.kind, ListKind::Generics { .. }) && !l.vertical());
    let argument_prefix = (list.is_some() || body == Some(Body::Fields))
        && matches!(part.role, Role::Comment(Kind::BlockComment(Doc::None)))
        && !part.text.contains(&b'\n')
        && previous.is_some_and(|p| {
            matches!(p.text, b"," | b"(" | b"[")
                || matches!(p.role, Role::Comment(Kind::LineComment(Doc::None)))
                    && list.as_deref().is_some_and(|l| l.kind.call())
                || p.text == b"<" && generic
                || p.text == b"{" && body == Some(Body::Fields)
        })
        && (flat_declaration || generic || tuple_fields || next.is_some_and(|p| part.shares_line(p, source)));
    if argument_prefix
        && !flat_declaration
        && next.is_some_and(|p| {
            list.as_deref().is_some_and(|l| {
                (matches!(l.kind, ListKind::Record | ListKind::Array { packed: false, .. })
                    && !matches!(p.text, b"}" | b"]")
                    || matches!(l.kind, ListKind::Types(g) if g.close == b')') && p.text != b")")
                    && l.vertical()
            }) || parameters && p.text != b")"
                || body == Some(Body::Fields) && list.is_none() && p.text != b"}" && !matches!(p.role, Role::Comment(_))
        })
    {
        lines.line();
    }
    let packed = list.as_deref().is_some_and(|l| l.vertical() && l.kind.packed());
    let after_element =
        packed && previous.is_some_and(|p| p.text == b",") && matches!(part.role, Role::Comment(Kind::LineComment(_)));
    let final_argument = next
        .is_some_and(|p| matches!(p.role, Role::CallClose) || tuple_fields && matches!(p.role, Role::TupleClose))
        && previous.is_some_and(|p| !matches!(p.text, b"," | b"("));
    let parameter_end = parameters && !flat_declaration && !argument_prefix && lines.bytes.last() == Some(&b',');
    let last_note = insert_comma
        && (matches!(part.role, Role::Comment(Kind::LineComment(Doc::None)))
            || body == Some(Body::Match)
                && matches!(part.role, Role::Comment(Kind::BlockComment(Doc::None)))
                && !part.text.contains(&b'\n'));
    let inline_comment = closing_body
        && matches!(body, Some(Body::InlineTail { .. }))
        && matches!(part.role, Role::Comment(Kind::BlockComment(_)));
    let trait_note = next.is_some_and(|p| matches!(p.role, Role::Brace(Body::Trait)) && p.text == b"{")
        && chains::token_width(part.text).is_some_and(|width| lines.column() + 1 + width <= lim.max);
    // Style 2021 fits the start of a trailing line comment inside the 80-column comment width.
    let mut separate = closing_body
        && parts.style == crate::StyleEdition::E2021
        && matches!(body, Some(Body::Block | Body::FunctionBlock))
        && matches!(part.role, Role::Comment(Kind::LineComment(Doc::None)))
        && previous.is_some_and(|p| p.text == b";")
        && lines.printed_width(0) >= 80;
    let mut item_note = false;
    if matches!(part.role, Role::Comment(Kind::LineComment(Doc::None)))
        && let Some(Part {
            role: Role::Attribute { parent, comma, .. },
            text,
            ..
        }) = previous
        && text.starts_with(b"#[")
    {
        if next.is_some_and(|p| matches!(p.role, Role::Attribute { .. })) {
            // Between attributes rustfmt counts the bytes of the whole comment and one leading space.
            let mut rows = source[part.range.clone()].split(|&b| b == b'\n');
            let first = rows.next().unwrap_or_default().trim_ascii_end().len();
            separate = rows.fold(first + 1, |width, row| {
                width + 1 + lines.depth * 4 + row.trim_ascii().len()
            }) > lim.max;
        } else if *parent == NodeKind::Field {
            separate = lines.printed_width(0) + 1 + chains::row_width(part.text) + usize::from(*comma) > lim.max;
        } else if *parent == NodeKind::Statement
            && let Some(frame) = parts.stack.iter().rev().find(|f| f.node.kind() == NodeKind::Statement)
        {
            // A macro statement uses the item rule. A binding needs no space for its terminator here.
            let expr = frame.node.child_nodes().find(|n| n.kind() != NodeKind::Attribute);
            item_note = expr.and_then(macro_args::call_group).is_some();
            let suffix = usize::from(frame.node.text().ends_with(b";") && !next.is_some_and(|p| p.text == b"let"))
                + usize::from(expr.is_some_and(|n| is_jump(n, source)));
            separate = !item_note && lines.printed_width(0) + 1 + chains::row_width(part.text) + suffix > lim.max;
        } else {
            item_note = *parent == NodeKind::Item;
        }
    }
    let inline = !separate
        && (flat_declaration
            || trait_note
            || inline_comment
            || last_note
            || field_note
            || parameter_end
            || argument_prefix
            || final_argument
            || after_element
            || previous.is_some_and(|p| p.shares_line(part, source)))
        && !lines.at_start()
        && !previous.is_some_and(|p| p.text == b"else")
        // Rustfmt puts a comment between a closing brace and `else` on its own row.
        && !next.is_some_and(|p| matches!(p.role, Role::WhereStart(_)) || p.text == b"else");
    // A comment can start the continuation before the first plus sign.
    let before_bound = next.is_some_and(|p| matches!(p.role, Role::AssociatedBound(_)));
    // A comment aligned with the closing brace before `else` stays at the brace indentation.
    let before_else = !inline
        && closing_body
        && previous.is_some_and(|p| p.text != b"{")
        && next.is_some_and(|brace| {
            let column = |at: usize| source[..at].iter().rev().take_while(|&&b| b != b'\n').count();
            source[brace.range.end..].trim_ascii_start().starts_with(b"else")
                && column(part.range.start) <= column(brace.range.start)
        });
    let alias_indent = next
        .is_some_and(|p| {
            before_bound
                || matches!(p.role, Role::TypeEquals { .. })
                    && !previous.is_some_and(|prev| matches!(prev.role, Role::WhereEnd))
        })
        .then_some((lines.depth + 1) * 4);
    let comment_indent = if before_else {
        Some(lines.depth.saturating_sub(1) * 4)
    } else {
        alias_indent
    };
    if !inline {
        if closing_body
            && !lines.at_start()
            && previous.is_some_and(|p| blank_line(&source[p.range.end..part.range.start]))
        {
            lines.line();
            lines.raw(b"\n");
        }
        lines.line();
        if let Some(indent) = comment_indent {
            lines.bytes.spaces(indent);
        }
    } else if parts.chain_comments.contains(&part.range.start)
        && let Some(prev) = previous.filter(|p| matches!(p.role, Role::Comment(Kind::BlockComment(Doc::None))))
    {
        // Only the question marks moved. Keep the whitespace between adjacent comments.
        for gap in source[prev.range.end..part.range.start].split(|&b| b == b'?') {
            lines.raw(gap);
        }
    } else if previous.is_some_and(|p| !matches!(p.text, b"(" | b"[") && !(generic && p.text == b"<"))
        && !(matches!(part.role, Role::Comment(Kind::BlockComment(_)))
            && next.is_some_and(|p| matches!(p.role, Role::Punct(b')'))))
    {
        lines.space();
    }
    if inline && part.range.start < lines.comments.0 && !lines.continued() && (parameters || part.ends_row(source)) {
        let column = lines.printed_width(0);
        let width = chains::row_width(part.text);
        if column.max(lines.comments.1) + width > lim.max {
            // Restart the alignment when padding alone would push the comment past the margin.
            lines.comments.1 = column;
        } else {
            lines.bytes.spaces(lines.comments.1.saturating_sub(column));
        }
    }
    let first_end = part.range.start + part.text.len();
    let grouped = first_end < part.range.end;
    // Style 2021 indents a comment-only block's continuation one space past the block indentation.
    let block_line = inline
        && parts.style == crate::StyleEdition::E2021
        && (body == Some(Body::ArmComments)
            || body == Some(Body::Block) && grouped && closing_body && previous.is_some_and(|p| p.text == b"{"));
    let column = if block_line {
        lines.depth * 4 + 1
    } else {
        lines.printed_width(0)
    };
    let continuation = if before_bound && grouped {
        alias_indent
    } else if block_line {
        Some(column)
    } else if grouped && inline && parts.style == crate::StyleEdition::E2021 && item_note {
        Some(lines.printed_width(0))
    } else if grouped && previous.is_some_and(Part::leads_empty_arm) {
        // Only the first comment line follows the extra indentation of the empty block.
        Some(lines.depth.saturating_sub(1) * 4)
    } else if grouped
        && inline
        && (closing_list.is_some()
            || closing_body && matches!(body, Some(Body::Fields | Body::Match))
            || parts.style == crate::StyleEdition::E2021
                && matches!(
                    body,
                    None | Some(
                        Body::Module | Body::Impl | Body::Trait | Body::Block | Body::FunctionBlock | Body::MatchArm
                    )
                )
                && (closing_body || previous.is_some_and(|p| matches!(p.text, b";" | b"}"))))
    {
        // A continuation aligns by display cells. A character without a known width has no column.
        if chains::token_width(&lines.bytes[lines.start..]).is_none() {
            return Err(part.range.clone());
        }
        Some(match closing_list {
            Some(list) if list.kind.call() => {
                if let ListLayout::Vertical {
                    comment_column: Some(prior_column),
                    ..
                } = list.layout
                {
                    lines.bytes.spaces(prior_column.saturating_sub(column));
                    prior_column
                } else if matches!(list.kind, ListKind::Arguments { packed: false, .. }) {
                    column
                } else {
                    let offset = match list.layout {
                        ListLayout::Vertical { element_column, .. } => element_column.saturating_sub(lines.depth * 4),
                        ListLayout::Horizontal { .. } => 0,
                    };
                    column.saturating_sub(offset + 1)
                }
            }
            // The earlier arms already reserved a comma for this comment group.
            _ if body == Some(Body::Match) && first_end == lines.comments.0 => column + 1,
            _ => column,
        })
    } else if grouped && closing_list.is_some() {
        Some(lines.depth * 4)
    } else {
        comment_indent
    };
    let closes_list = closing_list.is_some();
    if let Some(List {
        layout:
            ListLayout::Vertical {
                comment_column,
                element_column,
                alignment,
                ..
            },
        ..
    }) = list
    {
        if inline && !grouped && *alignment != 0 {
            let width = lines.printed_width(*element_column).saturating_sub(2);
            let padding = alignment.saturating_sub(width);
            if column + padding + part.text.len() <= lim.max {
                lines.bytes.spaces(padding);
            }
        }
        *element_column = lines.depth * 4;
        *comment_column = (inline && !grouped && previous.is_some_and(|p| p.text == b",")).then_some(column);
    }
    if matches!(part.role, Role::Comment(Kind::BlockComment(Doc::None)))
        && part.text.contains(&b'\n')
        && let Ok(text) = core::str::from_utf8(part.text)
    {
        // A comment between `for` and `await` follows the loop indentation, even after a label.
        let inline =
            inline && !parts.chain_comments.contains(&part.range.start) && !previous.is_some_and(|p| p.text == b"for");
        let indent = if inline && (parameters || parts.style == crate::StyleEdition::E2021) {
            column
        } else {
            lines.depth * 4
        };
        lines.block_comment(text, indent, inline);
    } else {
        lines.write(part.text.trim_ascii_end());
    }
    for line in source[first_end..part.range.end].split(|&b| b == b'\n').skip(1) {
        lines.line();
        if let Some(column) = continuation {
            lines
                .bytes
                .spaces(column + usize::from(closes_list && line.trim_ascii_start().starts_with(b"*")));
        }
        lines.write(line.trim_ascii());
    }
    if let Some(indent) = alias_indent
        && (!inline || grouped || matches!(part.role, Role::Comment(Kind::LineComment(_))))
        && next.is_some_and(|p| matches!(p.role, Role::TypeEquals { after_where: false, .. }))
    {
        lines.line();
        lines.bytes.spaces(indent);
        return Ok(());
    }
    if inline_comment {
        return Ok(());
    }
    if previous.is_some_and(|p| p.text == b"=" && matches!(p.role, Role::ValueAfter(_, _)))
        && matches!(part.role, Role::Comment(Kind::BlockComment(_)))
        && next.is_some_and(|p| matches!(p.role, Role::Comment(Kind::LineComment(_))) && part.shares_line(p, source))
    {
        return Ok(());
    }
    if previous.is_some_and(Part::closes_arm)
        && next.is_some_and(|p| matches!(p.role, Role::ArmComma { after_block: false }) && part.shares_line(p, source))
    {
        return Ok(());
    }
    let binding = previous.is_some_and(Part::binding_prefix);
    if (inline || argument_prefix)
        && !parameter_end
        && !closes_list
        && !closing_body
        && matches!(part.role, Role::Comment(Kind::BlockComment(_)))
        && previous
            .as_ref()
            .is_some_and(|p| !matches!(p.text, b";" | b"}") && !matches!(p.role, Role::WhereEnd))
        && let Some(p) = next.filter(|p| {
            if let Some(Role::Attribute { inline: single, parent: NodeKind::Field, .. }) = previous.map(|prev| &prev.role) {
                return *single && inline;
            }
            binding || trait_note || final_argument || flat_declaration || (generic || tuple_fields) && argument_prefix || part.shares_line(p, source)
                || previous.is_some_and(|prev| matches!(prev.role, Role::ValueAfter(n, _) if prev.text == b"=" && n.range().start == p.range.start))
        })
    {
        // A vertical argument reserves the comment allowance, a space, a comma and the closing delimiter.
        if argument_prefix
            && list.as_deref().is_some_and(|l| l.vertical() && l.kind.call())
            && lines.column() + p.text.len() + 9 > lim.max
        {
            lines.line();
        } else if argument_prefix
            && (tuple_fields && list.as_deref().is_some_and(List::vertical) || body == Some(Body::Fields))
            && let Some(field) = parts.stack.iter().rev().map(|f| f.node).find(|n| n.kind() == NodeKind::Field && n.range().start == p.range.start)
            && let width = type_width::field(lim, field).map_or_else(|| field.range().len(), usize::from)
            && let indent = lines.depth * 4
            && let extra = if !tuple_fields && matches!(p.role, Role::Attribute { .. }) { indent.saturating_sub(1) } else { 0 }
            && indent + part.text.len() + width + 9 + extra > lim.max
        {
            lines.line();
        } else if binding || parameters && argument_prefix && p.text != b")" || matches!(p.role, Role::RecordRest | Role::Word | Role::Prefix | Role::VisibilityEnd | Role::ShortIf { .. } | Role::Attribute { .. }) {
            lines.space();
        }
    } else if !(body == Some(Body::EmptyFields) && part.has_trailing_comment(next, source)) {
        lines.line();
    }
    Ok(())
}

fn needs_body_comma(body: Option<Body>, previous: Option<&Part<'_>>) -> bool {
    matches!(body, Some(Body::Fields | Body::Match))
        && previous.is_some_and(|p| {
            !matches!(p.role, Role::Comment(_) | Role::Attribute { .. })
                && !matches!(p.text, b"," | b"{")
                && (body != Some(Body::Match)
                    || p.text != b"}"
                    || matches!(p.role, Role::Brace(Body::Block | Body::Match)))
        })
}

fn next_is_item(current: &Part<'_>, next: Option<&Part<'_>>, headers: &Headers, parent: Option<Body>) -> bool {
    // A folded block and the final field or arm still need their closing punctuation.
    if matches!(
        parent,
        Some(Body::InlineTail { .. } | Body::ClosureTail { .. } | Body::ArmTail)
    ) {
        return false;
    }
    next.is_some_and(|p| {
        // A nested match needs its comma before the final comment. Leave the brace on the current line.
        !((p.text == b"}" || parent == Some(Body::Match) && matches!(p.role, Role::Comment(_)))
            && needs_body_comma(parent, Some(current)))
            && !headers.last().is_some_and(|&(brace, _, _)| brace == p.range.start)
            && !matches!(
                p.role,
                Role::Generic
                    | Role::CallOpen(..)
                    | Role::EmptyCall(_, false)
                    | Role::GroupComment(_)
                    | Role::Infix
                    | Role::Binary(_)
                    | Role::Postfix(_)
                    | Role::RecordClose
                    | Role::ParametersClose
            )
            && !matches!(p.text, b"=" | b";" | b"," | b"." | b"?" | b")" | b"]" | b"else")
    })
}

fn keyword_before_group(text: &[u8]) -> bool {
    matches!(
        text,
        b"let" | b"for" | b"if" | b"while" | b"match" | b"in" | b"return" | b"break" | b"yield"
    )
}

fn write_part(
    lines: &mut Lines<'_>,
    part: &Part<'_>,
    previous: Option<&Part<'_>>,
    next: Option<&Part<'_>>,
    bodies: &Bodies,
    source: &[u8],
) -> LayoutResult<()> {
    let lim = lines.lim;
    let prior = previous.map_or(&[][..], |p| p.text);
    match part.role {
        Role::ArrayValues(array) => {
            let last = array.child_nodes().last().map(|n| n.range());
            for child in array.children() {
                if let Element::Node(value) = child {
                    let text = value.text();
                    // The last value and its comma can reach the limit. Earlier values leave one column free.
                    lines.packed_separator(chains::row_width(text) - usize::from(last == Some(value.range())));
                    lines.write(value.text());
                    lines.write(b",");
                }
            }
            lines.line();
        }
        Role::MacroRules(item) => {
            let saved = (lines.bytes.len(), lines.start, lines.depth);
            // A rewritten expansion row past the limit keeps the source, as rustfmt keeps a body that it cannot fit.
            // A matcher row can pass the limit in style 2024, where a short block shares it.
            let past = |text: &[u8]| {
                text.split(|&b| b == b'\n')
                    .any(|row| chains::row_width(row) > lim.max && !row.windows(2).any(|pair| pair == b"=>"))
            };
            if lines.rules(item, part.range.start, source).is_none()
                || past(&lines.bytes[saved.0..]) && !past(part.text)
            {
                lines.bytes.truncate(saved.0);
                lines.start = saved.1;
                lines.depth = saved.2;
                lines.write(part.text);
            }
            if part.ends_item(next, source) {
                lines.line();
            }
        }
        Role::ProtectedItem => {
            lines.write(part.text);
            if part.ends_item(next, source) {
                lines.line();
            }
        }
        Role::SkippedItem(node) => {
            lines.skipped_item(node, previous, source);
            if part.ends_item(next, source) {
                lines.line();
            }
        }
        Role::OriginalExpression => {
            if previous.is_some_and(|p| matches!(p.role, Role::Word)) {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::VisibilityEnd => {
            // Both styles keep two spaces after visibility when a comment separates a tuple field from its attribute.
            lines.write(part.text);
            lines.bytes.spaces(2);
        }
        Role::Attribute {
            node,
            free,
            inline,
            parameter,
            field,
            comma,
            ..
        } => {
            let start = lines.start;
            if let Some(node) = node {
                lines.attribute(node, comma, free);
            } else {
                lines.write(part.text);
            }
            let split = parameter.is_some_and(|(name, ty)| {
                // Reserve the space after the attribute and the final comma.
                let end = lines.column() + 2 + usize::from(name);
                end > lim.max || end + 2 <= lim.max && end + 2 + usize::from(ty) > lim.max
            }) || field.is_some_and(|width| lines.column() + 2 + usize::from(width) > lim.max);
            if inline && !split && start == lines.start && !next.is_some_and(|p| matches!(p.role, Role::Comment(_))) {
                lines.space();
            } else {
                lines.end_line(part.has_trailing_comment(next, source));
            }
        }
        Role::ImplFor(width) => {
            if lines.bytes.len() - lines.start + 5 + usize::from(width) > lim.max {
                lines.type_line((lines.depth + 1) * 4);
            } else {
                lines.space();
            }
            lines.write(b"for");
            lines.space();
        }
        Role::TypeOpen => {
            if type_width::separate_prefix(prior) || keyword_before_group(prior) {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::IndexOpen(_)
        | Role::DeclaredType { .. }
        | Role::RepeatSeparator(_)
        | Role::Binary(_)
        | Role::ValueAfter(_, _)
        | Role::LetElse { .. }
        | Role::Guard(_)
        | Role::ArmArrow(_)
        | Role::ArmComments { .. }
        | Role::Alternative { .. }
        | Role::ShortIf { .. } => return Err(part.range.clone()),
        Role::EmptyWhere(explicit) => {
            let separate = !explicit && lines.at_start() && next.is_some_and(|p| p.text == b"{");
            lines.space();
            lines.write(b"where");
            if separate {
                lines.line();
            }
        }
        Role::WhereComma => {
            if !next.is_some_and(|p| matches!(p.role, Role::WhereEnd)) {
                lines.write(b",");
                lines.end_line(part.has_trailing_comment(next, source));
            }
        }
        Role::WhereEnd => {
            if previous.is_none_or(|p| matches!(p.role, Role::WhereStart(_) | Role::Comment(_))) {
                return Err(part.range.clone());
            }
            if !next.is_some_and(|p| p.text == b";") {
                lines.write(b",");
                if !next.is_some_and(|p| matches!(p.role, Role::Brace(Body::EmptyFields))) {
                    lines.end_line(part.has_trailing_comment(next, source));
                }
            }
            lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
        }
        Role::ArmComma { after_block } => {
            if !after_block {
                lines.write(b",");
            }
            lines.end_line(part.has_trailing_comment(next, source));
        }
        Role::BinderClose => {
            lines.write(b">");
            lines.space();
        }
        Role::TupleIndex => lines.write(part.text),
        Role::Generic | Role::Postfix(_) => {
            if part.text == b"."
                && next.is_some_and(|p| matches!(p.role, Role::TupleIndex))
                && previous.is_some_and(|p| {
                    matches!(p.role, Role::Word)
                        && p.range.end < part.range.start
                        && p.text.first().is_some_and(u8::is_ascii_digit)
                        && p.text.last().is_some_and(u8::is_ascii_digit)
                })
            {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::Range => {
            if prior == b"let" || prior.ends_with(b".") {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::Prefix => {
            if previous.is_some_and(|p| matches!(p.role, Role::Word)) {
                lines.space();
            }
            if let Some(words) = part.text.strip_prefix(b"&")
                && words.iter().any(u8::is_ascii_whitespace)
                && !words.contains(&b'/')
            {
                lines.write(b"&");
                for word in words.split(u8::is_ascii_whitespace).filter(|w| !w.is_empty()) {
                    lines.write(word);
                    lines.space();
                }
            } else {
                lines.write(part.text);
                if part.text.last().is_some_and(u8::is_ascii_alphabetic) {
                    lines.space();
                }
            }
        }
        Role::Infix | Role::ReturnBound => {
            lines.space();
            lines.write(part.text);
            lines.space();
        }
        Role::Punct(b';')
            if part.range.is_empty()
                && matches!(
                    bodies.last(),
                    Some(Body::LetElse(_) | Body::ArmTail | Body::InlineTail { .. })
                ) => {}
        Role::Punct(b';') => {
            lines.write(b";");
            if part.ends_item(next, source) {
                lines.line();
            }
        }
        Role::Punct(b',') | Role::ListComma(_) => {
            if !next.is_some_and(|n| matches!(n.text, b")" | b"]" | b">")) {
                lines.write(b",");
                if matches!(part.role, Role::Punct(_)) && bodies.last() == Some(&Body::Fields) {
                    lines.end_line(part.has_trailing_comment(next, source));
                } else if !next.is_some_and(|n| n.text == b"}") {
                    lines.space();
                }
            } else {
                match part.role {
                    Role::ListComma(true) => lines.write(b","),
                    Role::ListComma(false) => {}
                    _ => return Err(part.range.clone()),
                }
            }
        }
        Role::Punct(b':') => {
            lines.write(b":");
            lines.space();
        }
        Role::TypeEquals { width, after_where } => {
            if after_where {
                lines.line();
                lines.bytes.spaces((lines.depth + 1) * 4);
            } else {
                lines.space();
            }
            lines.write(b"=");
            let width = usize::from(width);
            let indent = (lines.depth + 1) * 4;
            if width != 0 && lines.bytes.len() - lines.start + 2 + width > lim.max && indent + width < lim.max {
                lines.line();
                lines.bytes.spaces(indent);
            } else {
                lines.space();
            }
        }
        Role::RootColon => return Err(part.range.clone()),
        Role::Punct(b'=') => {
            lines.space();
            lines.write(b"=");
            lines.space();
        }
        Role::Punct(b'&' | b'*') => {
            if matches!(prior, b"let" | b"return" | b"mut" | b"const" | b"for" | b"impl") {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::Punct(b'{') | Role::Punct(b'}') => return Err(part.range.clone()),
        Role::GroupEdge if part.text == b")" => {
            lines.line();
            lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
            lines.write(b")");
        }
        Role::GroupEdge => {
            if keyword_before_group(prior) {
                lines.space();
            }
            lines.write(b"(");
            lines.line();
            lines.depth += 1;
        }
        Role::GroupComment(true) => {
            lines.line();
            lines.write(part.text.trim_ascii_end());
            lines.line();
        }
        Role::GroupComment(false) => lines.write(part.text),
        Role::Punct(b'(') if keyword_before_group(prior) => {
            lines.space();
            lines.write(part.text);
        }
        Role::Punct(_) => lines.write(part.text),
        Role::Word | Role::OriginalSignature => {
            if part.text == b"where" {
                return Err(part.range.clone());
            }
            if previous.is_some_and(|p| {
                matches!(p.role, Role::Word)
                    || matches!(p.role, Role::TupleIndex)
                    || matches!(p.text, b")" | b"]" | b"}" | b">")
            }) {
                lines.space();
            }
            lines.write(part.text);
            if part.text == b"extern" && next.is_some_and(|p| matches!(p.text, b"fn" | b"{")) {
                lines.write(b" \"C\"");
            }
        }
        Role::EmptyCall(..)
        | Role::WhereColon(_)
        | Role::WhereStart(_)
        | Role::WhereBound
        | Role::AssociatedBound(_)
        | Role::TraitColon { .. }
        | Role::TraitBound
        | Role::OpenPipe(_)
        | Role::ClosureComma(_)
        | Role::ClosePipe(..)
        | Role::ListOpen(_, _)
        | Role::CallOpen(_, _, _, _)
        | Role::Comment(_)
        | Role::ElementComma(_)
        | Role::CallClose
        | Role::TupleClose
        | Role::RecordValue(_)
        | Role::RecordComma
        | Role::RecordClose
        | Role::RecordRest
        | Role::ParametersComma
        | Role::ParametersClose
        | Role::ArrayClose
        | Role::Brace(_)
        | Role::Import(..)
        | Role::Macro(_, _, _) => return Err(part.range.clone()),
    }
    Ok(())
}

#[expect(clippy::too_many_arguments, reason = "the renderer state of one macro group")]
fn write_macro_group(
    lines: &mut Lines<'_>,
    node: SyntaxNode<'_>,
    lists: &Lists,
    source: &[u8],
    layout: macro_args::Layout,
    in_match: bool,
    receiver: Option<&BrokenChain>,
    file: bool,
) -> LayoutResult<bool> {
    let lim = lines.lim;
    let style = lines.style;
    let text = node.text();
    let suffix = &source[node.range().end..];
    if matches!(layout, macro_args::Layout::Array)
        && let Some((tuple, count)) = macro_args::repeated_tuple(lim, node, (lines.depth + 1) * 4)
    {
        lines.write(b"[");
        lines.line();
        lines.depth += 1;
        write_arguments(lines, tuple, macro_args::Layout::Separate, true)?;
        lines.write(b";");
        lines.line();
        lines.write(count);
        lines.line();
        lines.depth -= 1;
        lines.write(b"]");
        return Ok(false);
    }
    if matches!(layout, macro_args::Layout::Separate)
        && let Some((inner, layout, shape)) = macro_args::nested_arguments(lim, node, style)
        && macro_args::literals_fit(lim, inner, (lines.depth + 1) * 4, style)
    {
        lines.write(&source[node.range().start..inner.range().start]);
        write_macro_arguments(lines, inner, layout, shape, true)?;
        lines.write(&source[inner.range().end..node.range().end]);
        return Ok(false);
    }
    if matches!(layout, macro_args::Layout::Format(2))
        && let Some(args) = macro_args::comparison_array(lim, node)
    {
        lines.write(b"(");
        lines.depth += 1;
        lines.line();
        lines.write(args.first);
        lines.line();
        lines.write(args.prefix);
        let vertical = lines.column() + args.shape.width > lim.max || style == crate::StyleEdition::E2024;
        write_macro_arguments(lines, args.array, macro_args::Layout::Array, args.shape, vertical)?;
        if args.comma {
            lines.write(b",");
        }
        lines.line();
        lines.depth -= 1;
        lines.write(b")");
        return Ok(false);
    }
    let shape = macro_args::Shape::measure(lim, node);
    // Style 2021 measures a single method of an assertion before the statement semicolon.
    let semicolon = style == crate::StyleEdition::E2021
        && matches!(layout, macro_args::Layout::Assertion)
        && shape.as_ref().is_some_and(|s| s.count == 1)
        && suffix.trim_ascii_start().starts_with(b";")
        && macro_args::MethodChain::plain(node);
    // Rustfmt formats the sole argument of a call and the value of a vertical field at their column.
    let next = suffix.trim_ascii_start();
    let (in_place, closing) = match lists.last() {
        Some(l) if matches!(l.kind, ListKind::SingleArgument { .. }) => {
            (next.starts_with(b")"), closing_width(lim, suffix))
        }
        Some(l) if l.kind == ListKind::Record && l.vertical() => (matches!(next.first(), Some(b',' | b'}')), 1),
        _ => (false, closing_width(lim, suffix)),
    };
    if file
        && shape.as_ref().is_none_or(|s| !s.simple)
        // A horizontal list only limits a macro on its opening row. Spacing alone can still change there.
        && (in_place || lists.last().is_none_or(|list| {
            !list.on_row(lines)
        }) || macro_input::untidy(node))
        && let Some(argument) = lines.macro_call(
            node,
            source,
            usize::from(closing) - usize::from(semicolon),
            in_place,
            lists
                .last()
                .and_then(|list| list.nested_room(lim, lines.bytes.len(), lines.start)),
        )
    {
        lines.write(&argument);
        return Ok(false);
    }
    let mut chain_column = lines.column();
    if style == crate::StyleEdition::E2021 && matches!(layout, macro_args::Layout::Separate) && text.contains(&b'\n') {
        for (closers, list) in lists.iter().rev().enumerate() {
            let Some(room) = list.nested_room(lim, lines.bytes.len(), lines.start) else {
                break;
            };
            chain_column = chain_column.max(lim.max + closers - room);
        }
    }
    let chain = match layout {
        macro_args::Layout::Assertion => shape.is_none() || text.contains(&b'|') && text.contains(&b'!'),
        macro_args::Layout::Separate => {
            (shape.is_none()
                || style == crate::StyleEdition::E2021
                    && !lists.is_empty()
                    && chain_column + shape.as_ref().map_or(0, |s| s.width) > lim.max)
                && macro_args::MethodChain::plain(node)
        }
        _ => false,
    };
    if chain
        && let Some(chain) = macro_args::MethodChain::read(
            lim,
            node,
            style,
            layout,
            chain_column,
            lines.depth * 4,
            usize::from(closing_width(lim, suffix)),
        )
    {
        let start = lines.bytes.len();
        let row = lines.start;
        let type_depth = lines.type_depth;
        lines.write(b"(");
        if chain.separate {
            lines.line();
            lines.depth += 1;
        }
        for (new_line, link, predicate) in chain.rows(node) {
            if new_line {
                lines.line();
                lines.depth += usize::from(chain.indent);
            }
            let mut rows = link.split(|&b| b == b'\n');
            lines.write(rows.next().expect("chain link"));
            if let Some(last) = rows.clone().next_back() {
                let indent = last.len() - last.trim_ascii_start().len();
                // A closure ending in a chain keeps one level below the enclosing method.
                let indent = if last.trim_ascii_start().starts_with(b".") {
                    indent.saturating_sub(4)
                } else {
                    indent
                };
                for row in rows {
                    lines.line();
                    let spaces = row.len() - row.trim_ascii_start().len();
                    if spaces == row.len() {
                        lines.raw(b"\n");
                    } else {
                        lines.write(&row[spaces.min(indent)..]);
                    }
                }
            }
            if let Some(macro_args::MethodEnd::Call {
                group,
                closure,
                vertical,
            }) = predicate
            {
                write_arguments(lines, *group, macro_args::Layout::Separate, *vertical)?;
                if *closure {
                    lines.write(b")");
                }
            } else if let Some(macro_args::MethodEnd::Macro(tail)) = predicate {
                use macro_args::PredicateLayout;
                if tail.layout == PredicateLayout::Closure {
                    lines.depth += 1;
                    lines.line();
                }
                lines.write(tail.header);
                if tail.layout == PredicateLayout::Arguments {
                    lines.depth += 1;
                    lines.line();
                }
                lines.write(tail.first);
                if tail.layout == PredicateLayout::Arguments {
                    lines.line();
                } else {
                    lines.space();
                }
                lines.write(tail.second);
                if tail.layout == PredicateLayout::Arguments {
                    lines.depth -= 1;
                    lines.line();
                }
                lines.write(b")");
                if tail.layout == PredicateLayout::Closure {
                    lines.depth -= 1;
                    lines.line();
                }
                lines.write(b")");
            }
            lines.depth -= usize::from(new_line && chain.indent);
        }
        if chain.separate {
            lines.line();
            lines.depth -= 1;
        }
        lines.write(b")");
        // A continuation can move past the margin even when the method header fits.
        // The formatter cannot insert a break inside an opaque argument.
        if lines.bytes[start..]
            .split(|&b| b == b'\n')
            .skip(1)
            .any(|line| line.len() > lim.max && chains::token_width(line).is_none_or(|width| width > lim.max))
        {
            lines.bytes.truncate(start);
            lines.start = row;
            lines.type_depth = type_depth;
            lines.write(text);
            return Ok(true);
        }
        return Ok(false);
    }
    let Some(shape) = shape else {
        if text.starts_with(b"(")
            && (text[..text.len() - 1].trim_ascii_end().ends_with(b";")
                || text[1..].trim_ascii_start().starts_with(b"fn "))
            && macro_args::items(node, |_| {}).is_some()
        {
            lines.write(b"(");
            lines.line();
            lines.depth += 1;
            macro_args::items(node, |item| {
                lines.write(item);
                lines.line();
            })
            .ok_or_else(|| node.range())?;
            lines.depth -= 1;
            lines.write(b")");
            return Ok(false);
        }
        // A repeated vector can rejoin its binding after the count splits.
        if (matches!(layout, macro_args::Layout::Array) && macro_args::repetition(node)
            || matches!(layout, macro_args::Layout::Format(_)) && in_match
            || matches!(layout, macro_args::Layout::Separate)
                && lists.last().map_or_else(
                    || suffix.trim_ascii_start().starts_with(b";") || text.starts_with(b"["),
                    |list| {
                        list.vertical() || matches!(list.kind, ListKind::SingleArgument { .. } | ListKind::Array { .. })
                    },
                ))
            && macro_args::block_group(node)
        {
            let before = &source[..node.range().start];
            let path = before.trim_ascii_end();
            if path.ends_with(b"!") && !before[path.len()..].contains(&b'\n') {
                lines.raw(&before[path.len()..]);
            }
            lines.indented_or_kept(node);
        } else if lists
            .last()
            .is_some_and(|list| list.vertical() && matches!(list.kind, ListKind::SingleArgument { .. }))
            && node.parse_expression().is_some()
            && lines.moved(source, node.range().start)
        {
            // The rows of a kept group follow its opening delimiter to a new row. Rustfmt keeps the rows of a group
            // that holds no expressions.
            lines.indented_or_kept(node);
        } else {
            lines.write(text);
        }
        return Ok(true);
    };
    let mut limit = usize::MAX;
    let mut provisional = false;
    for (closers, list) in lists.iter().rev().enumerate() {
        let ListLayout::Horizontal { start, .. } = list.layout else {
            break;
        };
        if start < lines.start {
            break;
        }
        if matches!(
            list.kind,
            ListKind::ClosureArgument(_) | ListKind::SingleArgument { call_tries: None, .. }
        ) {
            break;
        }
        let Some(width) = list.nested_width(lim) else {
            provisional = true;
            break;
        };
        limit = limit.min(width.saturating_sub(lines.bytes.len() - start + closers));
    }
    if !provisional {
        let row = &lines.bytes[lines.start..];
        let (closing, dot) = closing_punctuation(lim, suffix, false, lists.iter().rev());
        // A macro inside the receiver must leave room for the chain's comma or semicolon.
        let reserve = dot
            && closing == 1
            && receiver.is_some_and(|c| {
                node.range().end < c.first_dot
                    && (source
                        .get(c.span.end..)
                        .is_some_and(|tail| tail.trim_ascii_start().starts_with(b";"))
                        || lists
                            .iter()
                            .rev()
                            .nth(1)
                            .is_some_and(|list| list.vertical() && list.trailing_comma()))
            });
        let jump = usize::from(row.trim_ascii_start().starts_with(b"return "));
        limit = limit.min(
            lim.max
                .saturating_sub(row.len() + usize::from(closing) + usize::from(reserve) + jump),
        );
    }
    // The macro restores the final comma after the argument chooses its row.
    let comma = shape.count == 1
        && !suffix.trim_ascii_start().starts_with(b".")
        && text[..text.len() - 1].trim_ascii_end().ends_with(b",");
    // Style 2021 measures a single method before the statement semicolon.
    if style == crate::StyleEdition::E2021
        && matches!(layout, macro_args::Layout::Assertion)
        && shape.count == 1
        && suffix.trim_ascii_start().starts_with(b";")
        && shape.width == limit.saturating_add(1)
        && text[1..]
            .split(|&b| b == b'(')
            .next()
            .is_some_and(|head| head.contains(&b'.'))
        && macro_args::MethodChain::plain(node)
    {
        limit += 1;
    }
    let vertical = shape.count != 0
        && (shape.width - usize::from(comma) > limit
            || shape.wraps_arguments
            || shape.alternative_prefix > (lim.max - 1).saturating_sub((lines.depth + 1) * 4));
    if vertical && !macro_args::literals_fit(lim, node, (lines.depth + 1) * 4, style) {
        lines.write(text);
        return Ok(true);
    }
    write_macro_arguments(lines, node, layout, shape, vertical)?;
    Ok(false)
}

fn write_macro_arguments(
    lines: &mut Lines<'_>,
    node: SyntaxNode<'_>,
    layout: macro_args::Layout,
    shape: macro_args::Shape,
    vertical: bool,
) -> LayoutResult<()> {
    let lim = lines.lim;
    let layout = match layout {
        macro_args::Layout::Assertion => macro_args::Layout::Format(1),
        other => other,
    };
    let layout = match layout {
        macro_args::Layout::Array if vertical && shape.short_values && node.text()[0] == b'[' => layout,
        macro_args::Layout::Separate if vertical && shape.short_values && node.text()[0] == b'(' => {
            macro_args::Layout::Array
        }
        macro_args::Layout::Format(index)
            if vertical
                && shape.count > usize::from(index)
                && macro_args::rows_fit(
                    lim,
                    node,
                    usize::from(index),
                    (lim.max - 1).saturating_sub((lines.depth + 1) * 4),
                ) =>
        {
            layout
        }
        _ => macro_args::Layout::Separate,
    };
    write_arguments(lines, node, layout, vertical)
}

fn write_arguments(
    lines: &mut Lines<'_>,
    node: SyntaxNode<'_>,
    layout: macro_args::Layout,
    vertical: bool,
) -> LayoutResult<()> {
    let lim = lines.lim;
    let text = node.text();
    lines.write(&text[..1]);
    if vertical {
        lines.line();
        lines.depth += 1;
    }
    let mut index = 0;
    macro_args::arguments(lim, node, vertical, |arg| {
        match arg.leading {
            Some(macro_args::Leading::Inline(note)) => {
                lines.write(note);
                lines.space();
            }
            Some(macro_args::Leading::Lines(notes)) => {
                for row in notes.split(|&b| b == b'\n') {
                    let row = row.trim_ascii_start();
                    if !row.is_empty() {
                        lines.write(row);
                        lines.line();
                    }
                }
            }
            None => {}
        }
        // Stringification can distinguish adjacent macro arguments from arguments separated by whitespace.
        if arg.separated {
            let split = match layout {
                macro_args::Layout::Format(fmt) => index == usize::from(fmt) || index == usize::from(fmt) + 1,
                macro_args::Layout::Array => {
                    // The nested list reserves one column for its separator.
                    lines.printed_width(0) + 1 + chains::row_width(arg.text) + usize::from(arg.comma) > lim.max - 1
                }
                _ => vertical,
            };
            if split {
                lines.line();
            } else {
                lines.space();
            }
        }
        // Only a gap before a top-level bar can break. Literals and nested groups keep their text.
        if vertical
            && let Some((&first, rest)) = arg.bars.split_first()
            && (lines.column() + arg.alternative_prefix() > lim.max - 1
                || chains::token_width(arg.text).is_some_and(|width| lines.column() + width > lim.max - 1))
        {
            // A short first operand can share its row with the second one.
            let (first, rest) = if chains::token_width(&arg.text[..first]).is_some_and(|width| width <= 4)
                && let Some((&next, tail)) = rest.split_first()
                && chains::token_width(&arg.text[..next]).is_some_and(|width| lines.column() + width < lim.max)
            {
                (next, tail)
            } else {
                (first, rest)
            };
            lines.write(&arg.text[..first]);
            lines.depth += 1;
            let mut start = first + 1;
            for &end in rest.iter().chain(&[arg.text.len()]) {
                lines.line();
                lines.write(&arg.text[start..end]);
                start = end + 1;
            }
            lines.depth -= 1;
        } else if vertical
            && (index == 0 || arg.separated)
            && let Some(dots) = arg.dots
            && let Some(&first) = dots.iter().next()
            && let Some(width) = chains::token_width(arg.text)
            && (lines.column() + width + usize::from(arg.comma || arg.separated) > lim.max
                || dots.depth > 1 && width > lim.call)
            && (dots.depth > 1 || first > 4 && (arg.separated || arg.comma))
            && lines.depth * 4 + first < lim.max
        {
            // A separate argument still has to fit its own method chain. A line end replaces the gap after a try.
            lines.write(arg.text[..first].trim_ascii_end());
            let short = first <= 4;
            lines.depth += 1;
            let mut from = first;
            for &to in dots.iter().skip(1).chain(&[arg.text.len()]) {
                if !short || from != first {
                    lines.line();
                }
                lines.write(arg.text[from..to].trim_ascii_end());
                from = to;
            }
            lines.depth -= 1;
        } else {
            lines.write(arg.text);
        }
        if arg.comma {
            lines.write(b",");
        }
        if let Some(note) = arg.trailing {
            lines.space();
            lines.write(note.trim_ascii_end());
            lines.line();
        }
        index += 1;
    })
    .ok_or_else(|| node.range())?;
    if vertical {
        lines.line();
        lines.depth -= 1;
    }
    lines.write(&text[text.len() - 1..]);
    Ok(())
}

/// Reserve the flat closing punctuation. A Rust call drops an optional comma in its flat layout.
fn closing_width(lim: crate::Limits, suffix: &[u8]) -> u8 {
    closing_punctuation(lim, suffix, false, core::iter::empty()).0
}

/// An indexed assignment reserves the equals sign and both spaces before it moves the value.
fn index_assignment(tail: &[u8]) -> bool {
    matches!(tail, [b'=', next, ..] if !matches!(next, b'=' | b'>'))
}

fn closing_punctuation<'a>(
    lim: crate::Limits,
    mut suffix: &[u8],
    closure: bool,
    mut parents: impl Iterator<Item = &'a List>,
) -> (u8, bool) {
    let mut width = 0;
    while let Some((&punct, rest)) = suffix.trim_ascii_start().split_first() {
        match punct {
            b',' if rest.trim_ascii_start().starts_with(b")") => {}
            b',' | b';' => return (width + 1, false),
            b'=' if closure && rest.starts_with(b">") => return (width + 5, false),
            b')' | b']' => {
                // A vertical list ends this line with the argument comma.
                if let Some(parent) = parents.next() {
                    if parent.vertical() {
                        return (width + u8::from(parent.trailing_comma()), false);
                    }
                    if parent.omit_comma
                        && matches!(parent.kind, ListKind::SingleArgument { .. })
                        && rest.trim_ascii_start().starts_with(b";")
                    {
                        return (width + 1, false);
                    }
                }
                width += 1;
            }
            b'?' => width += 1,
            _ => return (width, punct == b'.'),
        }
        if usize::from(width) >= lim.max {
            break;
        }
        suffix = rest;
    }
    (width, false)
}
