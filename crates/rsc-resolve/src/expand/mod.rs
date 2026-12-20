//! Local expansion in one immutable whole-crate view. Each round uses the module loader and import resolver.

mod matcher;
mod origins;

use crate::{Crate, Input, Loaded, collect};
pub use origins::{Anchor, Call, Capture, Contribution, Definition, Occurrence, Step};
use origins::{File, Piece, Stream, word};
use rsc_syntax::stream::{Fragment, Invisible, Span};
use rsc_syntax::{Kind, Literal, NodeKind as N, ParseError, SyntaxNode, parse};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

/// Invocation position selects the output grammar.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Form {
    /// Free or associated items.
    Item,
    /// An expression operand.
    Expression,
    /// A statement or the tail of a block.
    Statement,
    /// A type.
    Type,
    /// A pattern.
    Pattern,
}

pub(crate) struct Site<'t> {
    pub file: usize,
    pub node: SyntaxNode<'t>,
    pub group: SyntaxNode<'t>,
    pub scope: usize,
    pub form: Form,
    pub local: Option<usize>,
    pub previous: Option<usize>,
    pub parts: Vec<&'t str>,
    pub global: bool,
    pub owners: Vec<&'t str>,
}

/// Why the local proof cannot supply an answer. Only the compiler issues a verdict.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// No arm matched the input.
    NoMatch,
    /// Competing macro definitions or matcher transitions.
    Ambiguous,
    /// Invalid rule, fragment follower or metavariable.
    Definition,
    /// Incompatible repetition lengths or depths.
    Repetition,
    /// A committed fragment failed in the Rust grammar.
    Fragment(Fragment, Span, ParseError),
    /// The grammar rejected the input or output.
    Syntax(ParseError),
    /// The active feature set cannot justify this construct.
    Feature(&'static str),
    /// A language operation outside the local proof.
    Unsupported(String),
    /// A missing or unresolved macro.
    Unresolved(String),
    /// The host cannot decide a configuration option.
    Configuration,
    /// The host cannot supply this source.
    Missing(String),
    /// The crate recursion limit.
    Recursion(usize),
    /// The request exhausted a resource budget.
    Limit,
    /// The host cancelled the request.
    Cancelled,
}

/// An unavailable operation. A site is absent for a crate input failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Gap {
    /// Original invocation or declaration.
    pub site: Option<Span>,
    /// File index and range of the unresolved call in the final syntax tree.
    pub output: Option<(usize, Range<usize>)>,
    /// Written path or input name.
    pub name: String,
    /// Missing proof.
    pub reason: Error,
}

struct Budget<'a> {
    cancel: &'a dyn Fn() -> bool,
    ceiling: usize,
    steps: usize,
    tokens: usize,
    bytes: usize,
}

impl Budget<'_> {
    fn charge(&mut self, n: usize) -> Result<(), Error> {
        if (n >= 1024 || self.steps.is_multiple_of(1024)) && (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.steps = self.steps.checked_sub(n).ok_or(Error::Limit)?;
        Ok(())
    }

    fn emit(&mut self, p: &Piece) -> Result<(), Error> {
        self.tokens = self
            .tokens
            .checked_add(1)
            .filter(|&n| n <= self.ceiling)
            .ok_or(Error::Limit)?;
        self.bytes = self.bytes.checked_sub(p.text().len()).ok_or(Error::Limit)?;
        Ok(())
    }
}

/// A complete recomputation for a single unit and private or saved view. No result survives cancellation.
#[derive(Debug)]
pub struct Expanded<'s> {
    unit: String,
    root: String,
    input: Input<'s>,
    files: BTreeMap<String, File<'s>>,
    streams: BTreeMap<usize, Stream>,
    calls: Vec<Call>,
    gaps: Vec<Gap>,
}

struct Change {
    range: Range<usize>,
    output: Vec<Piece>,
}

#[derive(Default)]
struct Round {
    changes: BTreeMap<usize, Vec<Change>>,
    pending: Vec<Call>,
    gaps: Vec<Gap>,
    rescan: bool,
}

impl<'s> Expanded<'s> {
    /// Expand active local invocations. Use a distinct unit for each package, target, role and configuration slot.
    /// Keep the configuration and source revisions fixed for the request.
    ///
    /// # Errors
    /// Cancellation or a request limit discards the view. Other unavailable operations appear in the gaps.
    pub fn read(
        unit: &str,
        root: &str,
        input: Input<'s>,
        load: impl FnMut(&str) -> Option<&'s [u8]>,
        cancel: impl Fn() -> bool,
    ) -> Result<Self, Error> {
        Self::new(unit, root, input).expand(load, cancel)
    }

    fn new(unit: &str, root: &str, input: Input<'s>) -> Self {
        Self {
            unit: unit.to_owned(),
            root: root.to_owned(),
            input,
            files: BTreeMap::new(),
            streams: BTreeMap::new(),
            calls: Vec::new(),
            gaps: Vec::new(),
        }
    }

    fn expand(
        mut self,
        mut load: impl FnMut(&str) -> Option<&'s [u8]>,
        cancel: impl Fn() -> bool,
    ) -> Result<Self, Error> {
        let input = self.input;
        let mut budget = Budget {
            cancel: &cancel,
            ceiling: 0,
            steps: 1 << 24,
            tokens: 0,
            bytes: 64 << 20,
        };
        let mut source_tokens = 0usize;
        let mut source_bytes = 0usize;
        for _ in 0..256 {
            if cancel() {
                return Err(Error::Cancelled);
            }
            let mut included = BTreeSet::new();
            let mut duplicate = None;
            let loaded = Loaded::read(&self.root, &input, |path| {
                let id = self.files.len();
                let file = self.files.entry(path.to_owned()).or_insert_with(|| File {
                    id,
                    source: load(path),
                    counted: false,
                });
                if file.source.is_some() && !included.insert(file.id) {
                    duplicate = Some(path.to_owned());
                    return None;
                }
                if let Some(stream) = self.streams.get(&file.id) {
                    return Some(stream.buffer.items());
                }
                let source = file.source?;
                if !file.counted {
                    source_bytes = source_bytes.saturating_add(source.len());
                    if source_bytes > 64 << 20 {
                        return None;
                    }
                }
                let tree = parse(source, input.edition);
                if !file.counted {
                    source_tokens += tree.root().tokens().count();
                    file.counted = true;
                }
                Some(tree)
            });
            if source_bytes > 64 << 20 {
                return Err(Error::Limit);
            }
            if let Some(path) = duplicate {
                return Err(Error::Unsupported(format!("multiple inclusions of {path}")));
            }
            budget.ceiling = source_tokens.saturating_mul(64).min(2_097_152);
            let round = self.round(&loaded, &mut budget, &cancel)?;
            if round.changes.is_empty() {
                drop(loaded);
                self.gaps = round.gaps;
                self.invalidate_duplicates();
                if cancel() {
                    return Err(Error::Cancelled);
                }
                return Ok(self);
            }
            let mut updates = Vec::new();
            for (id, edits) in round.changes {
                let (_, tree) = loaded
                    .files
                    .iter()
                    .find(|(path, _)| self.files[path].id == id)
                    .ok_or(Error::Definition)?;
                updates.push((id, Stream::replace(self.streams.get(&id), id, tree, edits)?));
            }
            drop(loaded);
            self.calls.extend(round.pending);
            self.streams.extend(updates);
        }
        Err(Error::Limit)
    }

    fn round(&self, loaded: &Loaded<'_>, budget: &mut Budget, cancel: &impl Fn() -> bool) -> Result<Round, Error> {
        let mut round = Round::default();
        for (path, tree) in &loaded.files {
            if let Some(d) = tree.diagnostics().iter().find(|d| d.rejects_parse()) {
                round.gaps.push(Gap {
                    site: None,
                    output: None,
                    name: path.clone(),
                    reason: Error::Syntax(d.reason),
                });
            }
        }
        let limit = loaded
            .files
            .first()
            .and_then(|(_, t)| recursion_limit(t.root()))
            .unwrap_or(128);
        let model = loaded.model(&self.input, true);
        for &(file, node, name) in &model.attributes {
            let id = self.files[&loaded.files[file].0].id;
            round.gaps.push(Gap {
                site: Some(self.span(id, node)),
                output: None,
                name: name.to_owned(),
                reason: Error::Unsupported(name.to_owned()),
            });
        }
        for site in &model.sites {
            if cancel() {
                return Err(Error::Cancelled);
            }
            budget.charge(1)?;
            if self.calls.len() + round.pending.len() + round.gaps.len() >= 65_536 {
                return Err(Error::Limit);
            }
            let path = &loaded.files[site.file].0;
            let item = |d: usize| {
                let def = &model.defs[d];
                (self.files[&loaded.files[def.file].0].id, def.node)
            };
            let definition = site
                .local
                .or_else(|| model.macro_def(site.scope, &site.parts, site.global))
                .map(item);
            // A generated definition cannot displace a name from a different expansion
            // at an authored call. An authored declaration can shadow either one.
            if let (Some((file, node)), Some(previous)) = (definition, site.previous) {
                let context = self.span(file, node).context;
                let (other, old) = item(previous);
                let location = self.span(self.files[path].id, site.node);
                if context != 0 && context != location.context && context != self.span(other, old).context {
                    round.gaps.push(Gap {
                        site: Some(location),
                        output: Some((site.file, site.node.range())),
                        name: site.parts.join("::"),
                        reason: Error::Ambiguous,
                    });
                    continue;
                }
            }
            self.invoke(path, site, definition, limit, budget, &mut round)?;
            // A new macro definition can shadow a later textual call in this round.
            if round.rescan {
                break;
            }
        }
        if let Some(reason) = loaded.partial.or(model.partial) {
            round.gaps.push(Gap {
                site: None,
                output: None,
                name: self.root.clone(),
                reason: if reason == "cfg" {
                    Error::Configuration
                } else {
                    Error::Unsupported(reason.to_owned())
                },
            });
        }
        for path in &loaded.missing {
            round.gaps.push(Gap {
                site: None,
                output: None,
                name: path.clone(),
                reason: Error::Missing(path.clone()),
            });
        }
        Ok(round)
    }

    fn invoke(
        &self,
        path: &str,
        site: &Site<'_>,
        definition: Option<(usize, SyntaxNode<'_>)>,
        limit: usize,
        budget: &mut Budget,
        round: &mut Round,
    ) -> Result<(), Error> {
        let id = self.files[path].id;
        let at = self.pieces(id, site.node)?;
        let group = self.pieces(id, site.group)?;
        let Some(head) = at.first() else {
            return Err(Error::Definition);
        };
        let name = site.parts.join("::");
        let parent = head.step.as_ref().map(|s| s.call);
        let depth = parent.map_or(1, |p| self.calls[p].depth + 1);
        let location = self.span(id, site.node);
        let args = interior(&group)?;
        let index = self.calls.len() + round.pending.len();
        let result = if depth > limit {
            Err(Error::Recursion(limit))
        } else if let Some((f, node)) = definition {
            let body = node
                .child_nodes()
                .find(|n| n.kind() == N::TokenTree)
                .ok_or(Error::Definition)?;
            let rules = self.pieces(f, body)?;
            matcher::expand(interior(&rules)?, args, index, node.edition(), budget)
        } else {
            builtin(&name, args, head, index, &self.input, budget)
        };
        let mut matched = match result {
            Ok(m) => m,
            Err(e @ (Error::Limit | Error::Cancelled)) => return Err(e),
            Err(reason) => {
                round.gaps.push(Gap {
                    site: Some(location),
                    output: Some((site.file, site.node.range())),
                    name,
                    reason,
                });
                return Ok(());
            }
        };
        if site.form == Form::Expression {
            let buffer = origins::buffer(&matched.output, self.input.edition)?;
            let expression = buffer.expression();
            if let Some(error) = expression.diagnostics().iter().find(|d| d.rejects_parse()) {
                round.gaps.push(Gap {
                    site: Some(location),
                    output: Some((site.file, site.node.range())),
                    name,
                    reason: Error::Syntax(error.reason),
                });
                return Ok(());
            }
            for open in [true, false] {
                let mut p = Piece::marker(head, Invisible::Expression, open);
                p.derive(index, 0, &[], None);
                budget.emit(&p)?;
                if open {
                    matched.output.insert(0, p)
                } else {
                    matched.output.push(p)
                }
            }
        }
        // A nested item invocation can introduce a textual binding before the next call.
        round.rescan = matched.output.iter().any(|p| {
            matches!(p.text(), "macro_rules" | "macro_use" | "use") || site.form == Form::Item && p.text() == "!"
        });
        let def_span = definition.map(|(file, node)| self.span(file, node));
        let anchor = self.anchor(site, head);
        let call = Call {
            anchor: Some(anchor),
            site: location,
            definition: def_span,
            depth,
            parent,
            name,
            form: site.form,
            arm: definition.map(|_| matched.arm),
            captures: matched.captures,
            inputs: args.iter().map(|p| p.span.clone()).collect(),
        };
        round.changes.entry(id).or_default().push(Change {
            range: site.node.range(),
            output: matched.output,
        });
        round.pending.push(call);
        Ok(())
    }

    fn loaded(&self) -> Loaded<'_> {
        Loaded::read(&self.root, &self.input, |path| {
            let file = self.files.get(path)?;
            match self.streams.get(&file.id) {
                Some(stream) => Some(stream.buffer.items()),
                None => Some(parse(file.source?, self.input.edition)),
            }
        })
    }

    /// Resolve the final token streams with the existing module and visibility owners.
    pub fn facts(&self) -> Crate<'_> {
        let mut facts = Crate::from_loaded(self.loaded(), &self.input);
        facts.expansion = Some(self);
        if !self.gaps.is_empty() {
            facts.partial.get_or_insert("expansion");
        }
        facts
    }

    /// Recompute a candidate from exactly this view. No new host read can enter the comparison.
    ///
    /// # Errors
    /// Return the refusal of the new view or a missing input.
    pub fn revised<'a>(
        &'a self,
        path: &str,
        bytes: &'a [u8],
        cancel: impl Fn() -> bool,
    ) -> Result<Expanded<'a>, Error> {
        if self.source(path).is_none() {
            return Err(Error::Missing(path.to_owned()));
        }
        Expanded::read(
            &self.unit,
            &self.root,
            self.input,
            |p| {
                if p == path { Some(bytes) } else { self.source(p) }
            },
            cancel,
        )
    }

    /// Successful calls in expansion order.
    pub fn calls(&self) -> &[Call] {
        &self.calls
    }

    /// Each refusal in the last round. A gap precludes a complete result.
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// The source index in original spans. This is local to one view.
    pub fn file(&self, path: &str) -> Option<usize> {
        Some(self.files.get(path)?.id)
    }

    /// The original immutable bytes. Expanded ranges belong to the separate syntax view.
    pub fn source(&self, path: &str) -> Option<&'s [u8]> {
        self.files.get(path)?.source
    }
}

fn interior(group: &[Piece]) -> Result<&[Piece], Error> {
    match group {
        [open, body @ .., close] if open.open() && close.close() => Ok(body),
        _ => Err(Error::Definition),
    }
}

fn recursion_limit(root: SyntaxNode<'_>) -> Option<usize> {
    root.child_nodes().filter(|n| n.kind() == N::Attribute).find_map(|n| {
        let words = collect::tokens(n);
        match words.as_slice() {
            [
                ("#", _),
                ("!", _),
                ("[", _),
                ("recursion_limit", _),
                ("=", _),
                (value, _),
                ("]", _),
            ] => value.trim_matches('"').parse().ok(),
            _ => None,
        }
    })
}

fn builtin(
    name: &str,
    args: &[Piece],
    head: &Piece,
    call: usize,
    input: &Input<'_>,
    budget: &mut Budget,
) -> Result<matcher::Match, Error> {
    let mut out = head.clone();
    match name {
        "stringify" => {
            // Keep spelling observations even when the input came through an invisible group.
            let words: Vec<_> = args.iter().filter(|p| p.invisible.is_none()).collect();
            let text = match words.as_slice() {
                [p] if matches!(
                    p.kind,
                    Kind::Keyword | Kind::Ident | Kind::RawIdent | Kind::Literal(Literal::Integer(_))
                ) =>
                {
                    p.text().to_owned()
                }
                [a, op, b]
                    if matches!(a.kind, Kind::Ident | Kind::RawIdent)
                        && matches!(op.text(), "+" | "-" | "*" | "/")
                        && matches!(b.kind, Kind::Literal(Literal::Integer(_))) =>
                {
                    format!("{} {} {}", a.text(), op.text(), b.text())
                }
                _ => return Err(Error::Unsupported(name.to_owned())),
            };
            out.kind = Kind::Literal(Literal::Str);
            out.spelling = Arc::from(format!("{text:?}"));
        }
        "cfg" => {
            let words: Vec<_> = args.iter().map(|p| (p.text(), p.kind)).collect();
            let on = collect::evaluate(&words, input.cfg, 0).ok_or(Error::Configuration)?;
            out.kind = Kind::Keyword;
            out.spelling = Arc::from(if on { "true" } else { "false" });
        }
        "include" | "include_bytes" | "include_str" | "env" | "option_env" | "line" | "column" | "file"
        | "module_path" => return Err(Error::Unsupported(name.to_owned())),
        _ => return Err(Error::Unresolved(name.to_owned())),
    }
    out.derive(call, 0, &[], None);
    if let Some(step) = out.step.as_mut() {
        Arc::make_mut(step).contribution = Contribution::Combined;
    }
    budget.emit(&out)?;
    Ok(matcher::Match {
        arm: 0,
        captures: Vec::new(),
        output: vec![out],
    })
}
