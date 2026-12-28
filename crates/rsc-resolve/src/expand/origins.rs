//! Token contributions and logical anchors. Offsets and file indices are local to one immutable view.

use super::{Error, Expanded, Form, Site, Traced};
use rsc_syntax::stream::{Fragment, InputToken, Invisible, Spacing, TokenBuffer};
use rsc_syntax::{Doc, Edition, Kind, SyntaxNode, SyntaxTree, ast::pos};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::rc::Rc;
use std::sync::OnceLock;

/// The location and hygiene of one leaf, including each opening and closing delimiter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Span {
    /// Source unit in this revision. File numbers are local to this unit.
    pub unit: usize,
    /// Source index in this request.
    pub file: usize,
    /// Byte range in that source.
    pub range: Range<usize>,
    /// Expansion context. Zero denotes the root context.
    pub context: usize,
    /// Edition of the token.
    pub edition: Edition,
}

/// The structural key of an unambiguous call. A change to the selected definition invalidates the result independently.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Anchor {
    unit: String,
    owners: Vec<String>,
    path: String,
    global: bool,
    form: Form,
    parent: Option<(Rc<Anchor>, usize, Vec<usize>)>,
}

/// One concrete capture in the selected arm.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Capture {
    /// Metavariable without the dollar sign.
    pub name: String,
    /// Index at each surrounding matcher repetition.
    pub repetition: Vec<usize>,
    /// The captured tokens in order. Empty visibility has no tokens.
    pub inputs: Vec<Span>,
}

/// The observation that supplied a built-in result. The view keeps both the key and the read outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Observation {
    /// File number in the invoking view.
    File(usize),
    /// Variable name in the unit environment.
    Environment(String),
}

/// An invocation in this view. Indices never identify calls across revisions. Only a [`Traced`] view has the anchor, the
/// captures, the inputs and the operands.
#[derive(Debug)]
pub struct Call {
    /// Logical identity. Equal siblings invalidate the key.
    pub anchor: Option<Rc<Anchor>>,
    /// Source of the invocation.
    pub site: Span,
    /// Selected definition, absent for a built-in.
    pub definition: Option<Span>,
    /// The expansion that introduced this call.
    pub parent: Option<usize>,
    /// Written path.
    pub name: String,
    /// Grammar at this invocation.
    pub form: Form,
    /// Zero-based arm, absent for a built-in.
    pub arm: Option<usize>,
    /// All captures, including discarded inputs.
    pub captures: Vec<Capture>,
    /// All input spans, including spelling observations of built-ins.
    pub inputs: Vec<Span>,
    /// Calls that supplied the arguments of an eager built-in, in expansion order.
    pub operands: Vec<usize>,
    /// Host input of this call.
    pub observation: Option<Observation>,
    // Source inclusion preserves each token. A string or byte literal observes the whole file.
    pub(super) includes_source: bool,
    pub(super) depth: usize,
    // The edition that selects the panic macro. A definition with `edition_panic` defers to its call site.
    pub(super) edition: Option<Edition>,
    pub(super) transparency: crate::collect::Transparency,
    pub(super) imported: Option<super::Address>,
    pub(super) combinations: Box<[Combination]>,
}

/// One spelling dependency. A built-in observes all inputs together. Each template row forms its own name.
#[derive(Debug)]
pub(super) struct Combination {
    pub input: usize,
    pub previous: Option<Rc<Step>>,
    pub result: Option<Rc<Step>>,
}

/// How an expansion produced one token.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Contribution {
    /// Definition token.
    Definition,
    /// The defining unit of a `$crate` token, even through a forwarded capture.
    CrateRoot(usize),
    /// Rust source from an observed file.
    Included,
    /// A copy of an argument under this metavariable.
    Capture(String),
    /// The boundary of a group or the end of a statement, with no physical spelling.
    Boundary,
    /// A built-in result or an identifier formed from several spellings.
    Combined,
    /// The default message of an assertion. It names the condition for a person and follows each edit of it.
    Message,
}

/// A single edge in the chain from an output token to its original source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    /// Unit that performed this substitution. It can differ from the unit of its physical source.
    pub unit: usize,
    /// Expansion index in that unit.
    pub call: usize,
    /// Template token position.
    pub slot: usize,
    /// Template repetition path.
    pub repetition: Vec<usize>,
    /// Origin of this substitution.
    pub contribution: Contribution,
    /// Earlier substitution of the same input.
    pub previous: Option<Rc<Step>>,
}

/// A generated token. The expanded range belongs to its virtual file.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Occurrence<'a> {
    /// Range in the final syntax tree.
    pub range: Range<usize>,
    /// Authored token and its current context.
    pub span: Span,
    /// Most recent contribution.
    pub step: &'a Step,
}

#[derive(Debug)]
pub(super) struct File<'s> {
    pub id: usize,
    pub source: Option<&'s [u8]>,
    pub counted: bool,
    /// The tree of a module file. Each round shares it.
    pub tree: Option<SyntaxTree<'s>>,
    pub failure: Option<super::Failure>,
}

impl<'s> File<'s> {
    pub(super) fn read(id: usize, result: super::Read<&'s [u8]>) -> Self {
        Self {
            id,
            source: result.ok().flatten(),
            failure: result.err(),
            counted: false,
            tree: None,
        }
    }
}

/// The call that emits a token, as the number of its unit and its own number.
#[derive(Debug)]
pub(super) struct Caller {
    pub unit: usize,
    call: usize,
    /// The step of each token when no one follows the chains.
    step: Option<Rc<Step>>,
}

impl Caller {
    pub(super) fn new(unit: usize, call: usize, traced: bool) -> Self {
        let step = Step {
            unit,
            call,
            slot: 0,
            repetition: Vec::new(),
            contribution: Contribution::Definition,
            previous: None,
        };
        Self {
            unit,
            call,
            step: (!traced).then(|| Rc::new(step)),
        }
    }

    pub(super) fn traced(&self) -> bool {
        self.step.is_none()
    }
}

/// One token. The limits of a request keep each number of its span in 32 bits.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub kind: Kind,
    pub spelling: Rc<str>,
    pub spacing: Spacing,
    pub invisible: Option<(Invisible, bool)>,
    pub step: Option<Rc<Step>>,
    pub edition: Edition,
    pub unit: u16,
    pub file: u32,
    pub start: u32,
    pub end: u32,
    pub context: u32,
}

// Each token of a file with changes pays this cost.
const _: () = assert!(size_of::<Piece>() <= 48);

impl Piece {
    pub(super) fn span(&self) -> Span {
        Span {
            unit: self.unit.into(),
            file: self.file as usize,
            range: self.start as usize..self.end as usize,
            context: self.context as usize,
            edition: self.edition,
        }
    }

    pub(super) fn combined(&self, unit: usize) -> Option<Rc<Step>> {
        std::iter::successors(self.step.as_ref(), |step| step.previous.as_ref())
            .find(|step| step.unit == unit && step.contribution == Contribution::Combined)
            .cloned()
    }

    pub(super) fn text(&self) -> &str {
        &self.spelling
    }

    pub(super) fn input(&self) -> InputToken<'_> {
        InputToken {
            kind: self.kind,
            text: self.text(),
            spacing: self.spacing,
            edition: self.edition,
            invisible: self.invisible,
        }
    }

    pub(super) fn crate_root(&self) -> Option<usize> {
        if self.text() != "crate" {
            return None;
        }
        for step in std::iter::successors(self.step.as_deref(), |s| s.previous.as_deref()) {
            if let Contribution::CrateRoot(slot) = step.contribution {
                return Some(slot);
            }
        }
        None
    }

    pub(super) fn open(&self) -> bool {
        self.invisible
            .map_or_else(|| matches!(self.text(), "(" | "[" | "{"), |(_, open)| open)
    }

    pub(super) fn close(&self) -> bool {
        self.invisible
            .map_or_else(|| matches!(self.text(), ")" | "]" | "}"), |(_, open)| !open)
    }

    pub(super) fn marker(source: &Self, origin: Invisible, open: bool) -> Self {
        Self {
            kind: Kind::Whitespace,
            spelling: Rc::default(),
            spacing: Spacing::Alone,
            invisible: Some((origin, open)),
            ..source.clone()
        }
    }

    /// Turn this token into a generated name in its own edition. A keyword becomes a raw identifier where Rust has one.
    pub(super) fn name(&mut self, mut text: String) -> Result<(), Error> {
        let token = rsc_syntax::lex(text.as_bytes(), self.edition)
            .next()
            .ok_or(Error::Definition)?;
        if token.range.end != text.len() || token.error.is_some() {
            return Err(Error::Definition);
        }
        self.kind = match token.kind {
            Kind::Keyword if !matches!(text.as_str(), "crate" | "self" | "Self" | "super") => {
                text.insert_str(0, "r#");
                Kind::RawIdent
            }
            Kind::Ident | Kind::Keyword | Kind::Punct(b'_') => token.kind,
            _ => return Err(Error::Definition),
        };
        self.spelling = Rc::from(text);
        Ok(())
    }

    /// This token as the expansion of a call writes it.
    pub(super) fn derived(&self, by: &Caller, slot: usize, path: &[usize], variable: Option<&str>) -> Self {
        // `$crate` keeps its unit through each capture.
        let known = by.step.as_ref().filter(|_| self.text() != "crate");
        let step = known.cloned().unwrap_or_else(|| {
            let contribution = match variable {
                _ if self.invisible.is_some() => Contribution::Boundary,
                Some(name) => Contribution::Capture(name.to_owned()),
                None => Contribution::Definition,
            };
            Rc::new(Step {
                unit: by.unit,
                call: by.call,
                slot,
                repetition: path.to_vec(),
                contribution,
                previous: self.step.clone(),
            })
        });
        let written = self.invisible.is_none() && variable.is_none();
        Self {
            context: if written { pos(by.call + 1) } else { self.context },
            step: Some(step),
            spelling: self.spelling.clone(),
            ..*self
        }
    }
}

pub(super) fn word(tokens: &[Piece], at: usize) -> &str {
    tokens.get(at).map_or("", Piece::text)
}

pub(super) fn buffer(tokens: &[Piece], edition: Edition) -> Result<TokenBuffer, Error> {
    TokenBuffer::new(edition, tokens.iter().map(Piece::input)).map_err(Error::Syntax)
}

/// The tokens of a node without white space and comments. A buffer writes one space where two tokens have a gap.
pub(super) fn physical(unit: usize, id: usize, node: SyntaxNode<'_>) -> Result<Vec<Piece>, Error> {
    pieces(unit, id, node.edition(), node.tokens(), |range| node.slice(range))
}

/// As [`physical`], for the tokens of any text.
pub(super) fn pieces<'t>(
    unit: usize,
    id: usize,
    edition: Edition,
    tokens: impl Iterator<Item = (Kind, Range<usize>)>,
    text: impl Fn(Range<usize>) -> Option<&'t str>,
) -> Result<Vec<Piece>, Error> {
    let mut iter = tokens.peekable();
    let mut pieces = Vec::new();
    let unit = u16::try_from(unit).map_err(|_| Error::Limit)?;
    // Most spellings of a file occur again.
    let mut spellings: HashMap<&str, Rc<str>> = HashMap::new();
    while let Some((kind, range)) = iter.next() {
        if matches!(
            kind,
            Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
        ) {
            continue;
        }
        let spacing = match iter.peek() {
            Some((Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _)) | None => Spacing::Alone,
            Some((Kind::Punct(_), _)) if matches!(kind, Kind::Punct(_)) => Spacing::Joint,
            _ => Spacing::JointHidden,
        };
        let text = text(range.clone()).ok_or(Error::Definition)?;
        pieces.push(Piece {
            kind,
            spelling: spellings.entry(text).or_insert_with(|| Rc::from(text)).clone(),
            spacing,
            invisible: None,
            step: None,
            edition,
            unit,
            file: pos(id),
            start: pos(range.start),
            end: pos(range.end),
            context: 0,
        });
    }
    Ok(pieces)
}

#[derive(Debug)]
pub(super) struct Stream {
    pub buffer: TokenBuffer,
    pub pieces: Vec<Piece>,
}

/// The path of the file that an `include!` put at a byte of the file with a number. A token of a macro has none.
pub(super) fn included<'a>(
    streams: &'a BTreeMap<usize, Stream>,
    paths: &'a BTreeMap<usize, String>,
) -> impl Fn(usize, usize) -> Option<&'a str> {
    |id, byte| {
        let Stream { buffer, pieces } = streams.get(&id)?;
        let piece = pieces.get(buffer.holding(byte, 0)?)?;
        let path = paths.get(&(piece.file as usize)).filter(|_| piece.context == 0)?;
        Some(path)
    }
}

/// The tokens of a file after the expansion.
#[derive(Clone, Copy, Debug)]
pub struct Tokens<'a>(&'a Stream);

impl Tokens<'_> {
    /// The number of the token that holds a byte of the final syntax tree, its start and its source. The search starts at
    /// the token `near`.
    pub fn at(self, byte: usize, near: usize) -> Option<(usize, usize, Span)> {
        let Stream { buffer, pieces } = self.0;
        let index = buffer.holding(byte, near)?;
        Some((index, buffer.start(index)?, pieces.get(index)?.span()))
    }

    /// Whether the expansion wrote the `;` at a byte of the final syntax tree only to end the output of a call.
    pub fn ends(self, byte: usize) -> bool {
        let piece = self
            .0
            .buffer
            .holding(byte, 0)
            .and_then(|index| self.0.pieces.get(index));
        let step = piece.filter(|p| p.invisible.is_none()).and_then(|p| p.step.as_ref());
        step.is_some_and(|s| s.contribution == Contribution::Boundary)
    }
}

impl Stream {
    /// Without a place, the tokens get no tree.
    pub(super) fn new(mut pieces: Vec<Piece>, edition: Edition, place: Option<Fragment>) -> Result<Self, Error> {
        pieces.shrink_to_fit();
        let mut buffer = buffer(&pieces, edition)?;
        if let Some(place) = place {
            buffer = buffer.parsed(place);
        }
        Ok(Self { buffer, pieces })
    }
}

/// The first number of an output. A smaller number is a file.
pub(super) const OUTPUT: usize = 1 << (usize::BITS - 1);

/// A call of the running round with its output. The group makes one operand of an expression.
#[derive(Debug)]
pub(super) struct Output {
    pub call: Call,
    pub stream: Stream,
    pub group: Option<[Piece; 2]>,
}

/// The calls of a round in each file and each output: the bytes of the call and the index of its own output.
pub(super) type Edits = BTreeMap<usize, Vec<(Range<usize>, usize)>>;

/// Values with a fixed address, so a tree can borrow one while others come. Each block has twice the room of the block
/// before it.
#[derive(Debug)]
pub struct Arena<T>([OnceLock<Box<[OnceLock<T>]>>; 17]);

impl<T> Default for Arena<T> {
    fn default() -> Self {
        Self(std::array::from_fn(|_| OnceLock::new()))
    }
}

impl<T> Arena<T> {
    fn place(index: usize) -> (usize, usize) {
        let block = (index + 1).ilog2();
        (block as usize, index + 1 - (1 << block))
    }

    pub(super) fn get(&self, index: usize) -> Option<&T> {
        let (block, at) = Self::place(index);
        self.0.get(block)?.get()?.get(at)?.get()
    }

    /// The value at an index. It is `value` when the index had none.
    ///
    /// # Errors
    /// The index is above 131,070.
    pub fn set(&self, index: usize, value: T) -> Result<&T, Error> {
        let (block, at) = Self::place(index);
        let room = || (0..1usize << block).map(|_| OnceLock::new()).collect();
        let values = self.0.get(block).ok_or(Error::Limit)?.get_or_init(room);
        Ok(values[at].get_or_init(|| value))
    }

    fn into_values(self) -> impl Iterator<Item = T> {
        let blocks = self.0.into_iter().filter_map(OnceLock::into_inner);
        blocks.flatten().filter_map(OnceLock::into_inner)
    }
}

/// The rest of a file or an output while its calls get their outputs.
struct Frame {
    tokens: std::vec::IntoIter<Piece>,
    at: usize,
    calls: std::vec::IntoIter<(Range<usize>, usize)>,
    close: Option<Piece>,
}

impl Frame {
    fn new(
        buffer: Option<&TokenBuffer>,
        tokens: Vec<Piece>,
        mut calls: Vec<(Range<usize>, usize)>,
        close: Option<Piece>,
    ) -> Self {
        for (range, _) in &mut calls {
            *range = match buffer {
                // An attribute before a captured call joins its node but not its group.
                Some(buffer) => buffer.closed(buffer.indices(range.clone())),
                None => {
                    let index = |at| tokens.partition_point(|t| (t.start as usize) < at);
                    index(range.start)..index(range.end)
                }
            };
        }
        calls.sort_by_key(|(range, _)| range.start);
        Self {
            tokens: tokens.into_iter(),
            at: 0,
            calls: calls.into_iter(),
            close,
        }
    }
}

impl Expanded<'_> {
    /// Put each output of the round in the place of its call. `sources` has the tokens of each file without a stream.
    pub(super) fn splice(&mut self, mut edits: Edits, mut sources: BTreeMap<usize, Vec<Piece>>) -> Result<(), Error> {
        let mut outputs = Vec::new();
        for output in std::mem::take(&mut self.round).into_values() {
            self.calls.push(output.call);
            outputs.push(Some((output.stream, output.group)));
        }
        let mut nested = edits.split_off(&OUTPUT);
        for (id, calls) in edits {
            let mut pieces = Vec::new();
            let mut frames = vec![match self.streams.remove(&id) {
                Some(stream) => Frame::new(Some(&stream.buffer), stream.pieces, calls, None),
                None => Frame::new(None, sources.remove(&id).ok_or(Error::Definition)?, calls, None),
            }];
            // Each token moves once, at any depth of the calls.
            while let Some(frame) = frames.last_mut() {
                let Some((call, output)) = frame.calls.next() else {
                    pieces.extend(frame.tokens.by_ref());
                    pieces.extend(frame.close.take());
                    frames.pop();
                    continue;
                };
                let kept = call.start.checked_sub(frame.at).ok_or(Error::Definition)?;
                pieces.extend(frame.tokens.by_ref().take(kept));
                frame.tokens.by_ref().take(call.len()).for_each(drop);
                frame.at = call.end;
                let output_of = outputs.get_mut(output).and_then(Option::take);
                let (stream, group) = output_of.ok_or(Error::Definition)?;
                let (open, close) = group.map_or((None, None), |[open, close]| (Some(open), Some(close)));
                pieces.extend(open);
                let calls = nested.remove(&(OUTPUT + output)).unwrap_or_default();
                frames.push(Frame::new(Some(&stream.buffer), stream.pieces, calls, close));
            }
            self.streams
                .insert(id, Stream::new(pieces, self.input.edition, Some(Fragment::Item))?);
        }
        Ok(())
    }

    /// The token at the start byte `at` of a tree that the expansion wrote.
    pub(super) fn token(&self, id: usize, at: usize) -> Option<&Piece> {
        let stream = self.stream(id)?;
        stream
            .pieces
            .get(stream.buffer.indices(at..at.saturating_add(1)).next()?)
    }
}

impl Expanded<'_> {
    pub(super) fn pieces(&self, id: usize, node: SyntaxNode<'_>) -> Result<Cow<'_, [Piece]>, Error> {
        self.pieces_at(id, node, node.range())
    }

    pub(super) fn pieces_at(
        &self,
        id: usize,
        node: SyntaxNode<'_>,
        range: Range<usize>,
    ) -> Result<Cow<'_, [Piece]>, Error> {
        let pieces = match self.stream(id) {
            None => {
                let mut tokens = physical(self.slot(), id, node)?;
                tokens.retain(|p| range.contains(&(p.start as usize)));
                Cow::Owned(tokens)
            }
            Some(s) => Cow::Borrowed(&s.pieces[s.buffer.indices(range)]),
        };
        let comment = |p: &Piece| matches!(p.kind, Kind::LineComment(_) | Kind::BlockComment(_));
        if !pieces.iter().any(comment) {
            return Ok(pieces);
        }
        let mut tokens = Vec::with_capacity(pieces.len());
        for piece in pieces.iter() {
            if comment(piece) {
                rsc_syntax::stream::doc_attribute(piece.kind, piece.text(), |kind, text| {
                    tokens.push(Piece {
                        kind,
                        spelling: Rc::from(text),
                        spacing: Spacing::Alone,
                        ..piece.clone()
                    });
                })
                .map_err(Error::Syntax)?;
            } else {
                tokens.push(piece.clone());
            }
            if tokens.len() > 2_097_152 {
                return Err(Error::Limit);
            }
        }
        Ok(Cow::Owned(tokens))
    }

    pub(super) fn span(&self, id: usize, node: SyntaxNode<'_>) -> Span {
        self.span_at(id, node, node.range())
    }

    pub(super) fn site_span(&self, id: usize, site: &Site<'_>) -> Span {
        self.span_at(id, site.node, site.range.clone())
    }

    pub(super) fn span_at(&self, id: usize, node: SyntaxNode<'_>, range: Range<usize>) -> Span {
        if let Some(stream) = self.stream(id) {
            let tokens = &stream.pieces[stream.buffer.indices(range.clone())];
            if let (Some(first), Some(last)) = (tokens.first(), tokens.last()) {
                let mut span = first.span();
                if (last.unit, last.file) == (first.unit, first.file) && last.end >= first.start {
                    span.range.end = last.end as usize;
                }
                return span;
            }
        }
        Span {
            unit: self.links.slot,
            file: id,
            range,
            context: 0,
            edition: node.edition(),
        }
    }

    pub(super) fn anchor(&self, site: &Site<'_>, head: &Piece) -> Rc<Anchor> {
        let parent = head
            .step
            .as_ref()
            .and_then(|s| Some((self.call(s.call)?.anchor.clone()?, s.slot, s.repetition.clone())));
        Rc::new(Anchor {
            unit: self.unit.clone(),
            global: site.global,
            owners: site.owners.iter().map(|s| (*s).to_owned()).collect(),
            path: site.parts.join("::"),
            form: site.form,
            parent,
        })
    }

    pub(super) fn invalidate_duplicates(&mut self) {
        let mut unique = BTreeSet::new();
        let mut duplicates = BTreeSet::new();
        for key in self.calls.iter().filter_map(|c| c.anchor.clone()) {
            if !unique.insert(key.clone()) {
                duplicates.insert(key);
            }
        }
        for i in 0..self.calls.len() {
            let c = &self.calls[i];
            if c.anchor.as_ref().is_some_and(|a| duplicates.contains(a))
                || c.parent.is_some_and(|p| self.calls[p].anchor.is_none())
            {
                self.calls[i].anchor = None;
            }
        }
    }
}

impl Traced<'_> {
    /// All generated leaves of a file in syntax order. Use each step and its call to follow the input chain.
    pub fn occurrences(&self, path: &str) -> impl Iterator<Item = Occurrence<'_>> {
        self.file(path)
            .and_then(|id| self.streams.get(&id))
            .into_iter()
            .flat_map(|s| {
                s.pieces.iter().enumerate().filter_map(|(i, p)| {
                    Some(Occurrence {
                        range: s.buffer.range(i)?,
                        span: p.span(),
                        step: p.step.as_deref()?,
                    })
                })
            })
    }

    /// Trace an original token to every generated copy and combined use in the requested file.
    pub fn uses(&self, output: &str, file: usize, at: usize) -> impl Iterator<Item = Occurrence<'_>> {
        self.uses_in(output, self.links.slot, file, at)
    }

    /// Trace one input from a particular unit of the project. File numbers can coincide across units.
    pub fn uses_in(&self, output: &str, unit: usize, file: usize, at: usize) -> impl Iterator<Item = Occurrence<'_>> {
        let includes = move |span: &Span| span.unit == unit && span.file == file && span.range.contains(&at);
        // A producer precedes every consumer. Keep template slots and rows distinct through forwarding.
        let mut reads = BTreeSet::new();
        let mut names = BTreeSet::new();
        for (index, call) in self.calls.iter().enumerate() {
            for edge in &call.combinations {
                if includes(&call.inputs[edge.input])
                    || edge.previous.as_ref().is_some_and(|step| {
                        reads.contains(&step.call)
                            || names.contains(&(step.call, step.slot, step.repetition.as_slice()))
                    })
                {
                    if let Some(step) = &edge.result {
                        names.insert((index, step.slot, step.repetition.as_slice()));
                    } else {
                        reads.insert(index);
                        break;
                    }
                }
            }
            if call.arm.is_some() {
                continue;
            }
            let contents = !call.includes_source
                && unit == self.slot()
                && call.observation == Some(Observation::File(file))
                && self
                    .path(file)
                    .and_then(|p| self.source(p))
                    .is_some_and(|bytes| at < bytes.len());
            if contents || call.inputs.iter().any(includes) || call.operands.iter().any(|i| reads.contains(i)) {
                reads.insert(index);
            }
        }
        self.occurrences(output).filter(move |o| {
            if o.step.contribution == Contribution::Boundary {
                return false;
            }
            for step in std::iter::successors(Some(o.step), |s| s.previous.as_deref()) {
                if step.unit == self.slot() && step.contribution == Contribution::Combined {
                    return reads.contains(&step.call)
                        || names.contains(&(step.call, step.slot, step.repetition.as_slice()))
                        || self.calls[step.call].arm.is_some() && includes(&o.span);
                }
            }
            includes(&o.span)
        })
    }

    /// Generated token at a virtual byte position.
    pub fn origin(&self, path: &str, at: usize) -> Option<Occurrence<'_>> {
        let stream = self.streams.get(&self.file(path)?)?;
        let index = stream.buffer.holding(at, 0)?;
        let p = &stream.pieces[index];
        let range = stream.buffer.range(index)?;
        if !range.contains(&at) {
            return None;
        }
        Some(Occurrence {
            range,
            span: p.span(),
            step: p.step.as_deref()?,
        })
    }
}

impl Expanded<'_> {
    pub(crate) fn local_visible(&self, path: &str, declaration: usize, usage: usize) -> bool {
        let Some(id) = self.file(path).filter(|id| self.streams.contains_key(id)) else {
            return true;
        };
        let (Some(declared), Some(used)) = (self.token(id, declaration), self.token(id, usage)) else {
            return false;
        };
        let (declared, mut context) = (declared.span(), used.context as usize);
        // A captured token keeps its context. A template token can cross a mark only at the
        // definition site. A newer shadow must not capture it.
        for _ in 0..=self.calls.len() {
            if context == declared.context {
                return true;
            }
            let Some(call) = context.checked_sub(1).and_then(|i| self.calls.get(i)) else {
                return false;
            };
            if call.transparency == crate::collect::Transparency::Transparent {
                context = call.site.context;
                continue;
            }
            let Some(def) = call.definition.as_ref() else {
                return false;
            };
            if declared.unit != def.unit || declared.file != def.file || declared.range.start >= def.range.start {
                return false;
            }
            context = def.context;
        }
        false
    }

    /// The tokens of a file with changes.
    pub fn tokens(&self, path: &str) -> Option<Tokens<'_>> {
        self.streams.get(&self.file(path)?).map(Tokens)
    }
}

impl Traced<'_> {
    /// Compare a fresh candidate after deletion of an argument suffix. The caller must prove the
    /// semantics of each removed operation. A different transcription or observation blocks the edit.
    /// Only the default message of an assertion can change its text.
    pub fn same_except(&self, candidate: &Self, path: &str, deleted: Range<usize>) -> bool {
        let Some(id) = self.file(path) else { return false };
        let (Some(before), Some(after)) = (self.source(path), candidate.source(path)) else {
            return false;
        };
        let Some(removed) = before.get(deleted.clone()) else {
            return false;
        };
        if self.unit != candidate.unit
            || self.env != candidate.env
            || !self.links.same_revision(&candidate.links)
            || self.root != candidate.root
            || self.input.edition != candidate.input.edition
            || self.input.crates != candidate.input.crates
            || after.get(..deleted.start) != Some(&before[..deleted.start])
            || after.get(deleted.start..) != Some(&before[deleted.end..])
            || self.files.len() != candidate.files.len()
            || self.files.iter().any(|(name, file)| {
                candidate.files.get(name).is_none_or(|new| {
                    file.id != new.id || file.failure != new.failure || name != path && file.source != new.source
                })
            })
            || self.calls.len() != candidate.calls.len()
            || self.streams.keys().ne(candidate.streams.keys())
            || self.gaps.len() != candidate.gaps.len()
        {
            return false;
        }
        let moved = |span: &Span| {
            let mut s = span.clone();
            if s.unit == self.links.slot && s.file == id {
                if s.range.start >= deleted.end {
                    s.range.start -= deleted.len()
                }
                if s.range.end >= deleted.end {
                    s.range.end -= deleted.len()
                }
            }
            s
        };
        let next_line = before[deleted.end..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(before.len(), |n| deleted.end + n);
        for (a, b) in self.gaps.iter().zip(&candidate.gaps) {
            if a.name != b.name || a.reason != b.reason || a.site.as_ref().map(moved) != b.site {
                return false;
            }
            // An opaque invocation can read the edited file or observe a different line or column.
            if matches!(a.name.as_str(), "include" | "include_bytes" | "include_str") {
                return false;
            }
            if let Some(site) = &a.site
                && site.unit == self.links.slot
                && site.file == id
                && site.range.start >= deleted.end
                && (removed.contains(&b'\n') || site.range.start <= next_line)
            {
                return false;
            }
        }
        for (a, b) in self.calls.iter().zip(&candidate.calls) {
            if a.name != b.name
                || a.arm != b.arm
                || a.form != b.form
                || a.operands != b.operands
                || a.observation != b.observation
                || a.includes_source != b.includes_source
                || a.imported != b.imported
                || a.transparency != b.transparency
                || a.parent != b.parent
                || moved(&a.site) != b.site
                || a.definition.as_ref().map(moved) != b.definition
            {
                return false;
            }
        }
        for (file, stream) in &self.streams {
            let mut after = candidate.streams[file].pieces.iter();
            for p in &stream.pieces {
                let span = p.span();
                if span.unit == self.links.slot && span.file == id && deleted.contains(&span.range.start) {
                    if !matches!(
                        p.step.as_deref().map(|s| &s.contribution),
                        Some(Contribution::Capture(_))
                    ) {
                        return false;
                    }
                    continue;
                }
                let Some(q) = after.next() else { return false };
                let message = p
                    .step
                    .as_deref()
                    .is_some_and(|s| s.contribution == Contribution::Message);
                if p.text() != q.text() && !message
                    || p.kind != q.kind
                    || p.step != q.step
                    || p.invisible != q.invisible
                    || moved(&span) != q.span()
                    || p.spacing != q.spacing && matches!(p.kind, Kind::Punct(_))
                {
                    return false;
                }
            }
            if after.next().is_some() {
                return false;
            }
        }
        true
    }
}

/// A named definition in its logical unit and chain of enclosing items.
/// Neither its current file and byte offsets nor its contents enter the key.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Definition {
    unit: String,
    owners: Vec<(String, String)>,
}

impl crate::Crate<'_> {
    /// Adapt an item location from this view to a logical definition.
    /// Unnamed scopes and duplicate active siblings cannot establish continuity.
    pub fn definition_anchor(&self, mut file: usize, mut start: usize) -> Option<Definition> {
        use crate::collect::{direct, header};
        use rsc_syntax::NodeKind as N;
        let mut owners = Vec::new();
        let unit = self.expansion()?.unit.clone();
        for _ in 0..=self.files.len() {
            let mut at = self.files.get(file)?.1.root();
            let mut chain = Vec::new();
            loop {
                let node = at.child_nodes().find(|n| n.range().contains(&start))?;
                if node.kind() == N::Item {
                    let (kind, name) = header(&direct(node));
                    if name == "_"
                        || matches!(kind, "" | "impl" | "use")
                        || self.active(file, &node.range()) != Some(true)
                    {
                        return None;
                    }
                    if at.child_nodes().any(|s| {
                        s.kind() == N::Item
                            && s.range() != node.range()
                            && header(&direct(s)) == (kind, name)
                            && self.active(file, &s.range()) != Some(false)
                    }) {
                        return None;
                    }
                    chain.push((kind.to_owned(), name.to_owned()));
                    if node.range().start == start {
                        break;
                    }
                } else if node.kind() == N::Block {
                    return None;
                }
                at = node;
            }
            owners.extend(chain.into_iter().rev());
            let Some((parent, decl)) = self.declaration(file) else {
                owners.reverse();
                return Some(Definition { unit, owners });
            };
            file = parent;
            start = decl;
        }
        None
    }
}
