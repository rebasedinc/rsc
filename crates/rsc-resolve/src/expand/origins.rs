//! Token contributions and logical anchors. Offsets and file indices are local to one immutable view.

use super::{Change, Error, Expanded, Form, Site};
use rsc_syntax::stream::{InputToken, Invisible, Spacing, Span, TokenBuffer};
use rsc_syntax::{Doc, Edition, Kind, SyntaxNode};
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

/// The structural key of an unambiguous call. A change to the selected definition invalidates the result independently.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Anchor {
    unit: String,
    owners: Vec<String>,
    path: String,
    global: bool,
    form: Form,
    parent: Option<(Arc<Anchor>, usize, Vec<usize>)>,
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

/// An invocation in this view. Indices never identify calls across revisions.
#[derive(Debug)]
pub struct Call {
    /// Logical identity. Equal siblings invalidate the key.
    pub anchor: Option<Arc<Anchor>>,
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
    pub previous: Option<Arc<Step>>,
    pub result: Option<Arc<Step>>,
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
    pub previous: Option<Arc<Step>>,
}

/// A generated token. The expanded range belongs to its virtual file.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Occurrence<'a> {
    /// Range in the final syntax tree.
    pub range: Range<usize>,
    /// Authored token and its current context.
    pub span: &'a Span,
    /// Most recent contribution.
    pub step: &'a Step,
}

#[derive(Debug)]
pub(super) struct File<'s> {
    pub id: usize,
    pub source: Option<&'s [u8]>,
    pub counted: bool,
    pub revision: Option<rsc_syntax::ParseRevision<'s>>,
    pub failure: Option<super::Failure>,
}

impl<'s> File<'s> {
    pub(super) fn read(id: usize, result: super::Read<&'s [u8]>) -> Self {
        Self {
            id,
            source: result.ok().flatten(),
            failure: result.err(),
            counted: false,
            revision: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub kind: Kind,
    pub spelling: Arc<str>,
    pub spacing: Spacing,
    pub span: Span,
    pub invisible: Option<(Invisible, bool)>,
    pub step: Option<Arc<Step>>,
}

impl Piece {
    pub(super) fn combined(&self, unit: usize) -> Option<Arc<Step>> {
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
            span: &self.span,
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
            spelling: Arc::from(""),
            spacing: Spacing::Alone,
            span: source.span.clone(),
            invisible: Some((origin, open)),
            step: source.step.clone(),
        }
    }

    /// Turn this token into a generated name in its own edition. A keyword becomes a raw identifier where Rust has one.
    pub(super) fn name(&mut self, mut text: String) -> Result<(), Error> {
        let token = rsc_syntax::lex(text.as_bytes(), self.span.edition)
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
        self.spelling = Arc::from(text);
        Ok(())
    }

    pub(super) fn derive(&mut self, (unit, call): (usize, usize), slot: usize, path: &[usize], variable: Option<&str>) {
        let contribution = if self.invisible.is_some() {
            Contribution::Boundary
        } else if let Some(name) = variable {
            Contribution::Capture(name.to_owned())
        } else {
            self.span.context = call + 1;
            Contribution::Definition
        };
        self.step = Some(Arc::new(Step {
            unit,
            call,
            slot,
            repetition: path.to_vec(),
            contribution,
            previous: self.step.take(),
        }));
    }

    pub(super) fn trivia(&self) -> bool {
        self.invisible.is_none()
            && matches!(
                self.kind,
                Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
            )
    }
}

pub(super) fn word(tokens: &[Piece], at: usize) -> &str {
    tokens.get(at).map_or("", Piece::text)
}

pub(super) fn buffer(tokens: &[Piece], edition: Edition) -> Result<TokenBuffer, Error> {
    TokenBuffer::new(edition, tokens.iter().map(Piece::input)).map_err(Error::Syntax)
}

pub(super) fn physical(unit: usize, id: usize, node: SyntaxNode<'_>) -> Result<Vec<Piece>, Error> {
    let mut iter = node.tokens().peekable();
    let mut pieces = Vec::new();
    while let Some((kind, range)) = iter.next() {
        let spacing = match iter.peek() {
            Some((Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _)) | None => Spacing::Alone,
            Some((Kind::Punct(_), _)) if matches!(kind, Kind::Punct(_)) => Spacing::Joint,
            _ => Spacing::JointHidden,
        };
        let text = std::str::from_utf8(&node.source()[range.clone()]).map_err(|_| Error::Definition)?;
        pieces.push(Piece {
            kind,
            spelling: Arc::from(text),
            spacing,
            span: Span {
                unit,
                file: id,
                range,
                context: 0,
                edition: node.edition(),
            },
            invisible: None,
            step: None,
        });
    }
    Ok(pieces)
}

#[derive(Debug)]
pub(super) struct Stream {
    pub buffer: TokenBuffer,
    pub pieces: Vec<Piece>,
}

impl Stream {
    /// Apply the changes of one round. Move each unchanged token from the previous stream or from `source`.
    pub(super) fn replace(
        old: Option<Self>,
        source: Vec<Piece>,
        edition: Edition,
        mut changes: Vec<Change>,
    ) -> Result<Self, Error> {
        changes.sort_by_key(|c| c.range.start);
        let (previous, tokens) = old.map_or((None, source), |stream| (Some(stream.buffer), stream.pieces));
        let start = |at| tokens.partition_point(|t| t.span.range.start < at);
        let replaced: Vec<_> = changes
            .iter()
            .map(|c| match &previous {
                // An attribute before a captured call joins its node but not its group.
                Some(buffer) => buffer.closed(buffer.indices(c.range.clone())),
                None => start(c.range.start)..start(c.range.end),
            })
            .collect();
        let mut pieces = Vec::with_capacity(tokens.len());
        let mut tokens = tokens.into_iter();
        let mut before = 0;
        for (change, indices) in changes.into_iter().zip(replaced) {
            let kept = indices.start.checked_sub(before).ok_or(Error::Definition)?;
            pieces.extend(tokens.by_ref().take(kept));
            pieces.extend(change.output);
            tokens.by_ref().take(indices.len()).for_each(drop);
            before = indices.end;
        }
        pieces.extend(tokens);
        Ok(Self {
            buffer: buffer(&pieces, edition)?.with_items(),
            pieces,
        })
    }
}

impl Expanded<'_> {
    pub(super) fn pieces(&self, id: usize, node: SyntaxNode<'_>) -> Result<Vec<Piece>, Error> {
        self.pieces_at(id, node, node.range())
    }

    pub(super) fn pieces_at(&self, id: usize, node: SyntaxNode<'_>, range: Range<usize>) -> Result<Vec<Piece>, Error> {
        let mut pieces = match self.streams.get(&id) {
            None => {
                let mut tokens = physical(self.slot(), id, node)?;
                tokens.retain(|p| range.contains(&p.span.range.start));
                tokens
            }
            Some(s) => s.pieces[s.buffer.indices(range)].to_vec(),
        };
        pieces.retain(|p| !p.trivia());
        let comment = |p: &Piece| matches!(p.kind, Kind::LineComment(_) | Kind::BlockComment(_));
        if !pieces.iter().any(comment) {
            return Ok(pieces);
        }
        let mut tokens = Vec::with_capacity(pieces.len());
        for piece in pieces {
            if comment(&piece) {
                rsc_syntax::stream::doc_attribute(piece.kind, piece.text(), |kind, text| {
                    tokens.push(Piece {
                        kind,
                        spelling: Arc::from(text),
                        spacing: Spacing::Alone,
                        ..piece.clone()
                    });
                })
                .map_err(Error::Syntax)?;
            } else {
                tokens.push(piece);
            }
            if tokens.len() > 2_097_152 {
                return Err(Error::Limit);
            }
        }
        Ok(tokens)
    }

    pub(super) fn span(&self, id: usize, node: SyntaxNode<'_>) -> Span {
        self.span_at(id, node, node.range())
    }

    pub(super) fn site_span(&self, id: usize, site: &Site<'_>) -> Span {
        self.span_at(id, site.node, site.range.clone())
    }

    pub(super) fn span_at(&self, id: usize, node: SyntaxNode<'_>, range: Range<usize>) -> Span {
        if let Some(stream) = self.streams.get(&id) {
            let tokens = &stream.pieces[stream.buffer.indices(range.clone())];
            if let (Some(first), Some(last)) = (tokens.first(), tokens.last()) {
                let mut span = first.span.clone();
                if last.span.unit == span.unit && last.span.file == span.file && last.span.range.end >= span.range.start
                {
                    span.range.end = last.span.range.end;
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

    pub(super) fn anchor(&self, site: &Site<'_>, head: &Piece) -> Arc<Anchor> {
        let parent = head
            .step
            .as_ref()
            .and_then(|s| Some((self.calls[s.call].anchor.clone()?, s.slot, s.repetition.clone())));
        Arc::new(Anchor {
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

    /// All generated leaves of a file in syntax order. Use each step and its call to follow the input chain.
    pub fn occurrences(&self, path: &str) -> impl Iterator<Item = Occurrence<'_>> {
        self.file(path)
            .and_then(|id| self.streams.get(&id))
            .into_iter()
            .flat_map(|s| {
                s.pieces.iter().enumerate().filter_map(|(i, p)| {
                    Some(Occurrence {
                        range: s.buffer.range(i)?,
                        span: &p.span,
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
                        || self.calls[step.call].arm.is_some() && includes(o.span);
                }
            }
            includes(o.span)
        })
    }

    pub(crate) fn local_visible(&self, path: &str, declaration: usize, usage: usize) -> bool {
        let Some(stream) = self.file(path).and_then(|id| self.streams.get(&id)) else {
            return true;
        };
        let token = |at: usize| {
            stream
                .pieces
                .get(stream.buffer.indices(at..at.saturating_add(1)).next()?)
        };
        let (Some(declared), Some(used)) = (token(declaration), token(usage)) else {
            return false;
        };
        let mut context = used.span.context;
        // A captured token keeps its context. A template token can cross a mark only at the
        // definition site. A newer shadow must not capture it.
        for _ in 0..=self.calls.len() {
            if context == declared.span.context {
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
            if declared.span.unit != def.unit
                || declared.span.file != def.file
                || declared.span.range.start >= def.range.start
            {
                return false;
            }
            context = def.context;
        }
        false
    }

    /// Generated token at a virtual byte position.
    pub fn origin(&self, path: &str, at: usize) -> Option<Occurrence<'_>> {
        let stream = self.streams.get(&self.file(path)?)?;
        let index = stream
            .buffer
            .indices(at.saturating_add(1)..usize::MAX)
            .start
            .checked_sub(1)?;
        let p = &stream.pieces[index];
        let range = stream.buffer.range(index)?;
        if !range.contains(&at) {
            return None;
        }
        Some(Occurrence {
            range,
            span: &p.span,
            step: p.step.as_deref()?,
        })
    }
}

impl Expanded<'_> {
    /// Compare a fresh candidate after deletion of an argument suffix. The caller must prove the
    /// semantics of each removed operation. A different transcription or observation blocks the edit.
    /// Only the default message of an assertion can change its text.
    pub fn same_except(&self, candidate: &Expanded<'_>, path: &str, deleted: Range<usize>) -> bool {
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
                if p.span.unit == self.links.slot && p.span.file == id && deleted.contains(&p.span.range.start) {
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
                    || moved(&p.span) != q.span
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
