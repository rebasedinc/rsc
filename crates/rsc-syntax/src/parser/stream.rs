//! Direct input for expansion. The grammar consumes leaves. The byte view only supplies their spellings.

use super::{Grammar, Leaf, Parser, Records, Visibility, parse_tree};
use crate::format::{Placeholders, Position, expected};
use crate::{Edition, Kind, ParseDiagnostic, ParseError, SyntaxTree};
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

/// The grammar of an opaque capture. Identifiers, lifetimes and token trees stay transparent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fragment {
    /// An expression under the definition edition.
    Expr,
    /// An expression without a top-level underscore or const block.
    Expr2021,
    /// A pattern under the definition edition.
    Pat,
    /// A pattern without top-level alternatives.
    PatParam,
    /// A type.
    Ty,
    /// A path in type syntax.
    Path,
    /// A block expression.
    Block,
    /// An attribute item without the enclosing brackets.
    Meta,
    /// An optional visibility.
    Vis,
    /// One item.
    Item,
    /// One statement.
    Stmt,
    /// A possibly negative literal.
    Literal,
}

/// The origin of a delimiter with no physical spelling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Invisible {
    /// Rust protects the captured grammar from literal matching.
    MetaVar(Fragment),
    /// A procedural group can be transparent to the parser.
    Procedural,
    /// An expression result occupies one operand at the invocation site.
    Expression,
}

/// Adjacency of this token to the next one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Spacing {
    /// A gap separates the tokens.
    Alone,
    /// Adjacent punctuation can form a compound token.
    Joint,
    /// Adjacent tokens stay separate in a procedural token stream.
    JointHidden,
}

/// A physical or invisible leaf. Both delimiters of a group have their own spans.
#[derive(Clone, Debug)]
pub struct InputToken<'a> {
    /// Original token kind. An invisible delimiter has no physical kind.
    pub kind: Kind,
    /// Original spelling. The parser never scans this as source.
    pub text: &'a str,
    /// Adjacency to the next token.
    pub spacing: Spacing,
    /// Origin and side of an invisible delimiter. True opens a group.
    pub invisible: Option<(Invisible, bool)>,
    /// Edition of the token.
    pub edition: Edition,
}

/// What the grammar reads of one input leaf beside its text. Synthetic separators have no entry.
#[derive(Clone, Copy, Debug)]
pub struct Origin {
    /// Edition of the token.
    pub edition: Edition,
    /// Invisible group kind and side.
    pub invisible: Option<(Invisible, bool)>,
}

/// Input token ranges of one `cfg_select!` arm. The body excludes its optional branch braces.
#[derive(Debug, Eq, PartialEq)]
pub struct CfgArm {
    /// Configuration predicate or wildcard before the arrow.
    pub predicate: Range<usize>,
    /// Tokens to insert at the invocation.
    pub body: Range<usize>,
}

/// The parts of an `assert!` input. A comma and the custom message can follow the condition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Assertion {
    /// Number of input tokens in the condition.
    pub condition: usize,
    /// The pinned compiler's text of the condition for the default message.
    /// Absent with a custom message, above one line of 78 bytes and outside the checked rules.
    pub spelling: Option<String>,
}

/// The parts of a valid `format_args!` input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FormatArgs {
    /// Input index of the format string.
    pub template: usize,
    /// Each name that the format string takes from its scope, in the argument order of the compiler.
    /// The range holds the bytes of its first use in the literal.
    pub captures: Vec<(String, Range<usize>)>,
}

/// A parser input with a separate mapping from byte positions to input tokens.
#[derive(Debug)]
pub struct TokenBuffer {
    bytes: Vec<u8>,
    leaves: Vec<Leaf>,
    tables: Option<super::Tables>,
    starts: Vec<u32>,
    origins: Vec<Origin>,
    edition: Edition,
}

// Each token of an expanded file pays this cost.
const _: () = assert!(size_of::<Origin>() <= 4);

impl TokenBuffer {
    /// Build the cursor from classified tokens. Keep one byte position for each invisible delimiter.
    ///
    /// # Errors
    /// Reject malformed delimiters, empty physical leaves and buffers above 64 MiB.
    pub fn new<'a>(edition: Edition, tokens: impl IntoIterator<Item = InputToken<'a>>) -> Result<Self, ParseError> {
        let tokens = tokens.into_iter();
        let least = tokens.size_hint().0;
        let mut input = Self {
            edition,
            bytes: Vec::new(),
            leaves: Vec::with_capacity(least),
            tables: None,
            starts: Vec::with_capacity(least),
            origins: Vec::with_capacity(least),
        };
        let mut groups = Vec::new();
        let mut separate = false;
        for token in tokens {
            if input.starts.len() >= 2_097_152 {
                return Err(ParseError::SizeLimit);
            }
            let (kind, text) = if let Some((origin, open)) = token.invisible {
                let mut literal = false;
                if open {
                    if groups.len() == super::GROUP_LIMIT {
                        return Err(ParseError::DepthLimit);
                    }
                    groups.push((origin, input.leaves.len()));
                } else {
                    let (_, first) = groups.pop().filter(|g| g.0 == origin).ok_or(ParseError::Delimiter)?;
                    let mut inner = input.leaves[first..].iter_mut().filter(|l| l.kind != Kind::Whitespace);
                    if let (Some(marker), Some(value), None) = (inner.next(), inner.next(), inner.next())
                        && matches!((origin, marker.kind), (Invisible::MetaVar(_), Kind::Punct(b'(')))
                        && matches!(value.kind, Kind::Literal(_))
                    {
                        // A captured literal needs no boundary. A format macro reads it as its string.
                        literal = true;
                        marker.kind = Kind::Whitespace;
                        input.bytes[marker.start as usize] = b' ';
                    }
                }
                // Only a grammar that needs an operand boundary gets one. In particular an empty
                // visibility must not turn into a tuple. The matcher still sees the original group.
                match origin {
                    Invisible::Expression
                    | Invisible::MetaVar(
                        Fragment::Expr | Fragment::Expr2021 | Fragment::Pat | Fragment::PatParam | Fragment::Ty,
                    ) if !literal => {
                        if open {
                            (Kind::Punct(b'('), "(")
                        } else {
                            (Kind::Punct(b')'), ")")
                        }
                    }
                    _ => (Kind::Whitespace, " "),
                }
            } else {
                if token.text.is_empty()
                    || token.kind == Kind::Invalid
                    || matches!(token.kind, Kind::ForcedKeyword) && token.text.len() < 3
                    || matches!(token.kind, Kind::Punct(c) if token.text.as_bytes() != [c])
                {
                    return Err(ParseError::Expected("valid input token"));
                }
                (token.kind, token.text)
            };
            if separate && kind != Kind::Whitespace {
                input.push(Kind::Whitespace, " ")?;
            }
            let start = input.push(kind, text)?;
            input.starts.push(start);
            input.origins.push(Origin {
                edition: token.edition,
                invisible: token.invisible,
            });
            separate = kind != Kind::Whitespace && token.spacing == Spacing::Alone;
        }
        if !groups.is_empty() {
            return Err(ParseError::Delimiter);
        }
        Ok(input)
    }

    /// Add a leaf and return its start.
    fn push(&mut self, kind: Kind, text: &str) -> Result<u32, ParseError> {
        if self.bytes.len().saturating_add(text.len()) > 64 << 20 {
            return Err(ParseError::SizeLimit);
        }
        let start = u32::try_from(self.bytes.len()).map_err(|_| ParseError::SizeLimit)?;
        self.leaves.push(Leaf { start, kind });
        self.bytes.extend_from_slice(text.as_bytes());
        Ok(start)
    }

    /// Input token indices whose starts fall in this byte range.
    pub fn indices(&self, bytes: Range<usize>) -> Range<usize> {
        let index = |at| self.starts.partition_point(|&s| (s as usize) < at);
        index(bytes.start)..index(bytes.end)
    }

    /// The input token that holds a byte. The search starts at the token `near`, because a caller often reads places in
    /// their order.
    pub fn holding(&self, byte: usize, near: usize) -> Option<usize> {
        let before = |index: usize| self.starts.get(index).is_some_and(|&s| s as usize <= byte);
        let (mut low, mut step) = (if before(near) { near } else { 0 }, 1);
        while before(low + step) {
            low += step;
            step *= 2;
        }
        let rest = &self.starts[low..self.starts.len().min(low + step)];
        (low + rest.partition_point(|&s| s as usize <= byte)).checked_sub(1)
    }

    /// Extend a range of tokens over the markers around it, for each invisible group that has one end inside.
    /// The grammar skips some of these markers as trivia, so a node can start or end inside the group of a token.
    pub fn closed(&self, tokens: Range<usize>) -> Range<usize> {
        let (mut before, mut open) = (0usize, 0usize);
        for (_, opens) in self.origins[tokens.clone()].iter().filter_map(|o| o.invisible) {
            match (opens, open) {
                (true, _) => open += 1,
                (false, 0) => before += 1,
                (false, _) => open -= 1,
            }
        }
        let marker = |open| move |o: &&Origin| matches!(o.invisible, Some((_, opens)) if opens == open);
        let first = self.origins[..tokens.start].iter().rev().take(before);
        let last = self.origins[tokens.end..].iter().take(open);
        tokens.start - first.take_while(marker(true)).count()..tokens.end + last.take_while(marker(false)).count()
    }

    /// The first byte of an input token.
    pub fn start(&self, index: usize) -> Option<usize> {
        self.starts.get(index).map(|&start| start as usize)
    }

    /// The byte range occupied by an input token, without an inserted separator.
    pub fn range(&self, index: usize) -> Option<Range<usize>> {
        let start = *self.starts.get(index)?;
        let next = self.leaves().partition_point(|l| l.start <= start);
        Some(start as usize..self.leaves().get(next).map_or(self.bytes.len(), |l| l.start as usize))
    }

    /// The metadata for an input index, independent of the grammar view.
    pub fn origin(&self, index: usize) -> Option<Origin> {
        self.origins.get(index).copied()
    }

    fn parser(&self) -> Parser<'_> {
        let mut parser = Parser::new(&self.bytes, self.edition);
        parser.stream = Some(self);
        parser
    }

    /// Parse this immutable stream once, as the content of one place: items, statements, a type, a pattern or an expression.
    /// Keep the classified leaves and their origins available to other grammar entries.
    pub fn parsed(mut self, place: Fragment) -> Self {
        let grammar = match place {
            Fragment::Item => Grammar::Items,
            Fragment::Stmt => Grammar::Statements,
            Fragment::Ty => Grammar::Type,
            Fragment::Pat => Grammar::Pattern,
            _ => Grammar::Expression,
        };
        let leaves = core::mem::take(&mut self.leaves);
        let leaves = self.tables.take().map_or(leaves, |tables| tables.leaves.to_vec());
        self.tables = Some(parse_tree(self.parser(), Records::New(leaves), grammar, None));
        self
    }

    fn leaves(&self) -> &[Leaf] {
        self.tables.as_ref().map_or(&self.leaves, |t| &t.leaves)
    }

    /// The tree of [`Self::parsed`]. It shares the tables of this stream.
    pub fn tree(&self) -> Option<SyntaxTree<'_>> {
        Some(SyntaxTree::new(&self.bytes, self.tables.clone()?))
    }

    /// Parse one complete expression.
    pub fn expression(&self) -> SyntaxTree<'_> {
        let leaves = Records::New(self.leaves().to_vec());
        SyntaxTree::new(
            &self.bytes,
            parse_tree(self.parser(), leaves, Grammar::Expression, None),
        )
    }

    /// Split the input of `assert!` without the outer delimiters. The panic macro owns the message.
    /// The condition uses the full expression grammar in every edition.
    ///
    /// # Errors
    /// Return the first error in the condition or a missing comma before the message.
    pub fn assertion(&self) -> Result<Assertion, ParseDiagnostic> {
        let mut p = self.parser();
        p.tree.leaves = self.leaves();
        p.skip_trivia();
        p.expr();
        if !p.eof() && !p.at(b",") {
            p.missing_after("assertion comma");
        }
        let comma = p.tree.offset(p.pos);
        if let Some(error) = p.tree.errors.into_iter().next() {
            return Err(error);
        }
        let condition = self.indices(0..comma).end;
        // Only the default message contains the condition text.
        let spelling = if condition + 1 < self.starts.len() {
            None
        } else {
            let tree = self.expression();
            tree.root()
                .child_nodes()
                .next()
                .and_then(|node| super::spelling::condition(self, node, condition))
        };
        Ok(Assertion { condition, spelling })
    }

    // The only written token of an operand, when it is a string.
    fn string(&self, operand: Range<usize>) -> Option<(usize, Range<usize>, Placeholders<'_>)> {
        let mut tokens = operand.filter(|&i| self.origins[i].invisible.is_none());
        let (index, None) = (tokens.next()?, tokens.next()) else {
            return None;
        };
        let bytes = self.range(index)?;
        let leaf = self.leaves().partition_point(|l| (l.start as usize) < bytes.start);
        let Kind::Literal(form) = self.leaves()[leaf].kind else {
            return None;
        };
        let text = core::str::from_utf8(&self.bytes[bytes.clone()]).ok()?;
        Some((index, bytes, form.placeholders(text)?))
    }

    /// Check the input of `format_args!` without the outer delimiters. Expand a call in the first operand before.
    /// Only a literal in the call itself can take a name from its scope. The result of a macro cannot.
    ///
    /// # Errors
    /// Return the first error in an operand or in the format string. The compiler requires a use of each argument.
    pub fn format_args(&self) -> Result<FormatArgs, ParseDiagnostic> {
        let mut p = self.parser();
        p.tree.leaves = self.leaves();
        p.skip_trivia();
        if p.eof() {
            p.missing("format string");
        } else {
            p.expr();
        }
        let end = p.tree.offset(p.pos);
        // A name without an index belongs to the scope of the literal.
        let mut names = BTreeMap::new();
        let mut used = Vec::new();
        while !p.eof() && !p.rejected_since(0) {
            if !p.eat(b",") {
                p.missing_after("format argument comma");
            } else if !p.eof() {
                let start = p.pos;
                if let Some(name) = p.format_name() {
                    if names.insert(String::from(name), Some(used.len())).is_some() {
                        p.diagnostic_at(start, ParseError::Expected("unique argument name"));
                    }
                } else if !names.is_empty() {
                    p.diagnostic_at(start, ParseError::Expected("named argument"));
                }
                p.expr();
                used.push(false);
            }
        }
        if let Some(error) = p.tree.errors.into_iter().find(ParseDiagnostic::rejects_parse) {
            return Err(error);
        }
        let operand = self.indices(0..end);
        let direct = !self.origins[operand.clone()]
            .iter()
            .any(|o| matches!(o.invisible, Some((Invisible::Expression, _))));
        let (template, bytes, placeholders) = self.string(operand).ok_or_else(|| expected(0..end, "format string"))?;
        let mut captures = Vec::new();
        for placeholder in placeholders {
            let located = |range: Range<usize>| bytes.start + range.start..bytes.start + range.end;
            let placeholder = placeholder.map_err(|e| ParseDiagnostic {
                range: located(e.range),
                reason: e.reason,
            })?;
            if !matches!(&*placeholder.format, "" | "?" | "b" | "e" | "E" | "o" | "p" | "x" | "X") {
                return Err(expected(located(placeholder.value.range), "format type"));
            }
            // The compiler adds the arguments of new names in this order.
            let arguments = [Some(placeholder.value), placeholder.precision, placeholder.width];
            for argument in arguments.into_iter().flatten() {
                let index = match argument.position {
                    Position::Next(index) | Position::Index(index) => Some(index),
                    Position::Name(name) => match names.get(&name) {
                        Some(&index) => index,
                        // The compiler has at most 65,535 arguments.
                        None if direct && used.len() + captures.len() < usize::from(u16::MAX) => {
                            names.insert(name.clone(), None);
                            captures.push((name, argument.range.clone()));
                            None
                        }
                        None => return Err(expected(located(argument.range), "named argument")),
                    },
                };
                if let Some(index) = index {
                    *used
                        .get_mut(index)
                        .ok_or_else(|| expected(located(argument.range), "format argument"))? = true;
                }
            }
        }
        if used.contains(&false) {
            return Err(expected(bytes, "use of each argument"));
        }
        Ok(FormatArgs { template, captures })
    }

    /// Parse the arguments of `cfg_select!` without the outer delimiters.
    /// Check each arm as an item list, statement list, expression, type or pattern before selection.
    ///
    /// # Errors
    /// Return the first grammar error or reject an unsupported invocation position.
    pub fn cfg_select(&self, context: Fragment) -> Result<Vec<CfgArm>, ParseDiagnostic> {
        if !matches!(
            context,
            Fragment::Item | Fragment::Stmt | Fragment::Expr | Fragment::Ty | Fragment::Pat
        ) {
            return Err(ParseDiagnostic {
                range: 0..0,
                reason: ParseError::Expected("cfg_select position"),
            });
        }
        let mut p = self.parser();
        p.tree.leaves = self.leaves();
        p.skip_trivia();
        let mut arms = Vec::new();
        let offset = |i| super::offset(self.leaves(), self.bytes.len(), i);
        while !p.eof() {
            let start = p.end;
            if p.at(b"_") || matches!(p.current(), Some(Kind::Ident | Kind::RawIdent | Kind::Keyword)) {
                p.bump();
                if p.at(b"(") {
                    p.token_tree();
                } else if !p.at(b"=>") && p.eat(b"=") {
                    if matches!(
                        p.current(),
                        Some(Kind::Literal(crate::Literal::Str | crate::Literal::RawStr))
                    ) {
                        p.bump();
                    } else {
                        p.missing("configuration string");
                    }
                }
            } else {
                p.missing("configuration predicate");
            }
            let predicate = self.indices(offset(start)..offset(p.pos));
            p.expect("=>");
            let body = if p.at(b"{") {
                let first = p.pos + 1;
                if context == Fragment::Stmt {
                    p.block();
                } else {
                    p.bump();
                    match context {
                        Fragment::Item => p.items(true),
                        Fragment::Ty => p.ty(),
                        Fragment::Pat => p.pattern(true),
                        _ => _ = p.expr(),
                    }
                    p.expect("}");
                }
                self.indices(offset(first)..offset(p.end.saturating_sub(1)))
            } else {
                let first = p.end;
                p.cfg_select_expr();
                let body = self.indices(offset(first)..offset(p.pos));
                if matches!(context, Fragment::Item | Fragment::Ty | Fragment::Pat)
                    && p.tree.errors.is_empty()
                    && self.fragment_at(context, body.start)? != body.len()
                {
                    p.missing("end of cfg_select arm");
                }
                body
            };
            if let Some(error) = p.tree.errors.drain(..).find(|d| d.post_expansion_feature().is_none()) {
                return Err(error);
            }
            arms.push(CfgArm { predicate, body });
            p.eat(b",");
        }
        Ok(arms)
    }

    /// Parse one strict capture and return the number of input tokens it consumed.
    ///
    /// # Errors
    /// Return the first grammar error. An editor recovery cannot match an arm.
    pub fn fragment(&self, kind: Fragment) -> Result<usize, ParseDiagnostic> {
        self.fragment_at(kind, 0)
    }

    /// Start a strict capture at an input token. Return the number of tokens that this capture consumed.
    /// The cursor skips inserted whitespace. Diagnostics retain their coordinates in the full token buffer.
    ///
    /// # Errors
    /// Return a grammar error or a diagnostic at the end for an invalid cursor.
    pub fn fragment_at(&self, kind: Fragment, at: usize) -> Result<usize, ParseDiagnostic> {
        self.fragment_with_features(kind, at, |_| false)
    }

    /// Parse a strict fragment with the features of the invoking crate.
    /// A permitted feature cannot hide a later grammar error in the same capture.
    ///
    /// # Errors
    /// Return the first unpermitted diagnostic or reject an invalid cursor.
    pub fn fragment_with_features(
        &self,
        kind: Fragment,
        at: usize,
        enabled: impl Fn(&str) -> bool,
    ) -> Result<usize, ParseDiagnostic> {
        if at > self.starts.len() {
            return Err(ParseDiagnostic {
                reason: ParseError::Expected("input token"),
                range: self.bytes.len()..self.bytes.len(),
            });
        }
        let offset = self.starts.get(at).map_or(self.bytes.len(), |&s| s as usize);
        let first = u32::try_from(self.leaves().partition_point(|l| (l.start as usize) < offset))
            .expect("bounded token buffer");
        let mut p = self.parser();
        p.tree.leaves = self.leaves();
        p.pos = first;
        p.end = first;
        p.skip_trivia();
        let old = kind == Fragment::Expr2021 || kind == Fragment::Expr && self.edition < Edition::E2024;
        if old && matches!(p.word(), b"_" | b"const") {
            p.diagnostic(ParseError::Expected("expression"));
        } else {
            p.fragment(kind);
        }
        if p.end == first && kind != Fragment::Vis {
            p.diagnostic(ParseError::Expected("fragment"));
        }
        if let Some(error) = p.tree.errors.into_iter().find(|e| {
            e.post_expansion_feature().is_none()
                && !matches!(e.reason, ParseError::RequiresFeature(name) if enabled(name))
        }) {
            return Err(error);
        }
        // The semicolon of an expression statement remains available to the matcher.
        let end = if kind == Fragment::Stmt
            && p.end > first + 1
            && self.leaves()[p.end as usize - 1].kind == Kind::Punct(b';')
        {
            p.end - 1
        } else {
            p.end
        };
        let end = super::offset(self.leaves(), self.bytes.len(), end);
        let end = self.closed(at..self.indices(0..end).end).end;
        Ok(end - at)
    }
}

impl Parser<'_> {
    pub(super) fn fragment(&mut self, kind: Fragment) {
        match kind {
            Fragment::Expr | Fragment::Expr2021 => {
                if self.at(b"let") {
                    self.diagnostic(ParseError::Expected("expression"));
                } else {
                    self.expr();
                }
            }
            Fragment::Pat | Fragment::PatParam => {
                self.pattern(kind == Fragment::Pat && self.edition >= Edition::E2021);
            }
            Fragment::Ty => self.ty(),
            Fragment::Path => self.path(true),
            Fragment::Meta => self.attribute_item(),
            Fragment::Vis => self.visibility(Visibility::Item),
            Fragment::Block => self.block(),
            Fragment::Item => {
                if let Some(error) = self.declaration(false) {
                    self.tree.errors.push(error);
                }
            }
            Fragment::Stmt => self.statement(false),
            Fragment::Literal => {
                self.eat(b"-");
                if self.literal() {
                    self.bump();
                } else {
                    self.diagnostic(ParseError::Expected("literal"));
                }
            }
        }
    }
}

/// Supply the attribute tokens of a documentation comment at the macro boundary.
/// All of the tokens belong to the original comment. Leave the source tree unchanged.
///
/// # Errors
/// Reject a truncated comment or an unrepresentable raw string.
pub fn doc_attribute(kind: Kind, text: &str, mut emit: impl FnMut(Kind, &str)) -> Result<(), ParseError> {
    use crate::{Doc, Literal};
    let (doc, body) = match kind {
        Kind::LineComment(doc) => (doc, text.get(3..)),
        Kind::BlockComment(doc) => (doc, text.strip_suffix("*/").and_then(|s| s.get(3..))),
        _ => return Err(ParseError::Expected("documentation comment")),
    };
    let body = body
        .filter(|_| doc != Doc::None)
        .ok_or(ParseError::Expected("documentation comment"))?;
    let count = body
        .split('"')
        .skip(1)
        .map(|s| 1 + s.bytes().take_while(|&b| b == b'#').count())
        .max()
        .unwrap_or(0);
    if count > 255 {
        return Err(ParseError::SizeLimit);
    }
    let hashes = "#".repeat(count);
    let literal = alloc::format!("r{hashes}\"{body}\"{hashes}");
    emit(Kind::Punct(b'#'), "#");
    if doc == Doc::Inner {
        emit(Kind::Punct(b'!'), "!");
    }
    emit(Kind::Punct(b'['), "[");
    emit(Kind::Ident, "doc");
    emit(Kind::Punct(b'='), "=");
    emit(Kind::Literal(Literal::RawStr), &literal);
    emit(Kind::Punct(b']'), "]");
    Ok(())
}
