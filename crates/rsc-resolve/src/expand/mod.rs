//! Expansion in immutable project views. Each round uses the module loader and import resolver.

mod matcher;
mod observations;
mod origins;
mod project;

pub(crate) use project::{Address, Links};
pub use project::{Binding, Failure, Host, Link, Project, Read, Role, Unit};

use crate::{Crate, Input, Loaded, collect};
pub use origins::{Anchor, Call, Capture, Contribution, Definition, Observation, Occurrence, Step};
use origins::{File, Piece, Stream, word};
use rsc_syntax::stream::{Fragment, Invisible, Span};
use rsc_syntax::{Kind, Literal, NodeKind as N, ParseError, SyntaxNode};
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
    pub range: Range<usize>,
    pub operand: Option<Box<Site<'t>>>,
    pub scope: usize,
    pub form: Form,
    pub local: Option<usize>,
    pub previous: Option<usize>,
    pub parts: Vec<&'t str>,
    pub global: bool,
    pub owners: Vec<&'t str>,
}

impl Site<'_> {
    pub(crate) fn eager(&self) -> bool {
        !self.global
            && matches!(
                self.parts.as_slice(),
                ["include" | "include_bytes" | "include_str" | "env" | "option_env" | "concat"]
            )
    }
}

/// Why the resolver cannot supply an answer. Only the compiler issues a verdict.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// Missing, conflicting or cyclic project link.
    Graph(String),
    /// The selected declaration is private to its unit.
    Private(String),
    /// A failed host observation.
    Observation(String, Failure),
    /// A confirmed absent environment variable.
    Environment(String),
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
    /// An unavailable language operation.
    Unsupported(String),
    /// A missing or unresolved macro.
    Unresolved(String),
    /// The host cannot decide a configuration option.
    Configuration,
    /// The host cannot supply this source.
    Missing(String),
    /// The crate recursion limit.
    Recursion(usize),
    /// No matching steps remain for this unit.
    MatcherLimit {
        /// First call that exceeded the limit. Absent between calls.
        site: Option<Span>,
        /// Expansion round of the refusal.
        round: usize,
        /// Successful invocations before the refusal.
        calls: usize,
        /// Emitted tokens, including incomplete work.
        tokens: usize,
    },
    /// More expansion rounds would exceed the request budget.
    RoundLimit,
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
    calls: usize,
    round: usize,
    tokens: usize,
    bytes: usize,
}

impl Budget<'_> {
    fn charge(&mut self, n: usize) -> Result<(), Error> {
        if (n >= 1024 || self.steps.is_multiple_of(1024)) && (self.cancel)() {
            return Err(Error::Cancelled);
        }
        self.steps = self.steps.checked_sub(n).ok_or(Error::MatcherLimit {
            site: None,
            round: self.round,
            calls: self.calls,
            tokens: self.tokens,
        })?;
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
    links: Links,
    env: BTreeMap<String, Read<&'s str>>,
    observed: bool,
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
    files: BTreeMap<String, bool>,
    env: BTreeSet<String>,
    gaps: Vec<Gap>,
    rescan: BTreeSet<usize>,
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
        let mut load = load;
        Self::new(unit, root, input).expand(|p| Ok(load(p)), None, cancel)
    }

    fn new(unit: &str, root: &str, input: Input<'s>) -> Self {
        Self {
            unit: unit.to_owned(),
            links: Links::default(),
            env: BTreeMap::new(),
            observed: false,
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
        mut load: impl FnMut(&str) -> Read<&'s [u8]>,
        host: Option<&dyn Host<'s>>,
        cancel: impl Fn() -> bool,
    ) -> Result<Self, Error> {
        let input = self.input;
        self.observed |= host.is_some();
        let mut budget = Budget {
            cancel: &cancel,
            ceiling: 0,
            steps: 1 << 24,
            calls: 0,
            round: 0,
            tokens: 0,
            bytes: 64 << 20,
        };
        let mut source_tokens = 0usize;
        let mut source_bytes = 0usize;
        for iteration in 1..=256 {
            budget.round = iteration;
            if cancel() {
                return Err(Error::Cancelled);
            }
            let mut included = BTreeSet::new();
            let mut duplicate = None;
            let loaded = Loaded::read(&self.root, &input, !self.observed, |path| {
                let id = self.files.len();
                let file = self
                    .files
                    .entry(path.to_owned())
                    .or_insert_with(|| File::read(id, load(path)));
                if let Some(error) = file.failure {
                    return Err(error);
                }
                if file.source.is_some() && !included.insert(file.id) {
                    duplicate = Some(path.to_owned());
                    return Ok(None);
                }
                if let Some(stream) = self.streams.get(&file.id) {
                    return Ok(Some(stream.buffer.items()));
                }
                let Some(source) = file.source else { return Ok(None) };
                if !file.counted {
                    source_bytes = source_bytes.saturating_add(source.len());
                    if source_bytes > 64 << 20 {
                        return Ok(None);
                    }
                }
                let tree = file
                    .revision
                    .get_or_insert_with(|| rsc_syntax::ParseRevision::new(source, input.edition))
                    .snapshot();
                if !file.counted {
                    source_tokens += tree.root().tokens().count();
                    file.counted = true;
                }
                Ok(Some(tree))
            });
            if source_bytes > 64 << 20 {
                return Err(Error::Limit);
            }
            if let Some(path) = duplicate {
                return Err(Error::Unsupported(format!("multiple inclusions of {path}")));
            }
            budget.ceiling = source_tokens.saturating_mul(64).min(2_097_152);
            let round = self.round(&loaded, &mut budget, &cancel)?;
            if round.changes.is_empty() && round.files.is_empty() && round.env.is_empty() {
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
                updates.push((
                    id,
                    Stream::replace(self.streams.get(&id), self.slot(), id, tree, edits)?,
                ));
            }
            drop(loaded);
            for name in round.env {
                let read = host.map_or(Err(Failure::Unsupported), |h| h.env(&self.unit, &name));
                if let Ok(Some(value)) = read {
                    source_bytes = source_bytes.saturating_add(value.len());
                }
                self.env.insert(name, read);
            }
            for (path, rust) in round.files {
                let id = self.files.len();
                let mut file = File::read(id, load(&path));
                if let Some(bytes) = file.source {
                    source_bytes = source_bytes.saturating_add(bytes.len());
                    if source_bytes > 64 << 20 {
                        return Err(Error::Limit);
                    }
                    if rust {
                        source_tokens += rsc_syntax::lex(bytes, input.edition).count();
                    }
                    file.counted = true;
                }
                self.files.insert(path, file);
            }
            self.calls.extend(round.pending);
            self.streams.extend(updates);
        }
        Err(Error::RoundLimit)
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
        let model = loaded.model(&self.input, true, Some(self));
        for &(file, node, name) in &model.attributes {
            let id = self.files[&loaded.files[file].0].id;
            round.gaps.push(Gap {
                site: Some(self.span(id, node)),
                output: None,
                name: name.to_owned(),
                reason: Error::Unsupported(name.to_owned()),
            });
        }
        for outer in &model.sites {
            let mut site = outer;
            if !round.rescan.is_empty()
                && std::iter::successors(Some(site.scope), |&s| model.scopes[s].parent)
                    .take(model.scopes.len())
                    .any(|s| round.rescan.contains(&s))
            {
                continue;
            }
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
            let definition = loop {
                if let Some(def) = site.local {
                    break Ok(Address { unit: self.slot(), def });
                }
                let resolved = model.bound(
                    site.scope,
                    &site.parts,
                    site.global,
                    crate::Namespace::Macro,
                    self.crate_root(path, site.range.clone()),
                );
                if self.observed
                    && matches!(resolved, Err(Error::Unresolved(_)))
                    && let Some(child) = site.operand.as_deref()
                {
                    site = child;
                    continue;
                }
                break resolved;
            };
            // A generated definition cannot displace a name from a different expansion
            // at an authored call. An authored declaration can shadow either one.
            if let (Some(local), Some(previous)) = (site.local, site.previous) {
                let (file, node) = item(local);
                let context = self.span(file, node).context;
                let (other, old) = item(previous);
                let location = self.site_span(self.files[path].id, site);
                if context != 0 && context != location.context && context != self.span(other, old).context {
                    round.gaps.push(Gap {
                        site: Some(location),
                        output: Some((site.file, site.range.clone())),
                        name: site.parts.join("::"),
                        reason: Error::Ambiguous,
                    });
                    continue;
                }
            }
            let rules = match definition {
                Ok(addr) if addr.unit == self.slot() => {
                    let (f, node) = item(addr.def);
                    let body = node
                        .child_nodes()
                        .find(|n| n.kind() == N::TokenTree)
                        .ok_or(Error::Definition)?;
                    Some((self.span(f, node), self.pieces(f, body)?))
                }
                Ok(addr) => {
                    let (span, tokens) = self.links.rules(addr)?;
                    Some((span.clone(), tokens.to_vec()))
                }
                Err(Error::Unresolved(_)) => None,
                Err(reason) => {
                    round.gaps.push(Gap {
                        site: Some(self.site_span(self.files[path].id, site)),
                        output: Some((site.file, site.range.clone())),
                        name: site.parts.join("::"),
                        reason,
                    });
                    continue;
                }
            };
            self.invoke(path, site, rules, limit, budget, &mut round)?;
            // Only a macro-use module can introduce a textual binding to its parent.
            let mut scope = site.scope;
            while round.rescan.contains(&scope) && model.scopes[scope].macro_use {
                let parent = model.scopes[scope].parent.ok_or(Error::Definition)?;
                if parent >= scope {
                    return Err(Error::Definition);
                }
                round.rescan.insert(parent);
                scope = parent;
            }
            if round.rescan.contains(&0) {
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
        if self.observed {
            for import in &model.imports {
                if let Some(reason) = model.import_issue(import) {
                    let def = &model.defs[import.def];
                    let id = self.files[&loaded.files[def.file].0].id;
                    round.gaps.push(Gap {
                        site: Some(self.span(id, def.node)),
                        output: Some((def.file, def.node.range())),
                        name: import.binding.into(),
                        reason,
                    });
                }
            }
        }
        for path in loaded.missing.values().flatten() {
            round.gaps.push(Gap {
                site: None,
                output: None,
                name: path.clone(),
                reason: self.file_error(path),
            });
        }
        Ok(round)
    }

    fn invoke(
        &self,
        path: &str,
        site: &Site<'_>,
        mut definition: Option<(Span, Vec<Piece>)>,
        limit: usize,
        budget: &mut Budget,
        round: &mut Round,
    ) -> Result<(), Error> {
        let id = self.files[path].id;
        let at = self.pieces_at(id, site.node, site.range.clone())?;
        let group = self.pieces(id, site.group)?;
        let Some(head) = at.first() else {
            return Err(Error::Definition);
        };
        let name = site.parts.join("::");
        let parent = head.step.as_ref().map(|s| s.call);
        let depth = parent.map_or(1, |p| self.calls[p].depth + 1);
        let location = self.site_span(id, site);
        let args = interior(&group)?;
        let index = self.calls.len() + round.pending.len();
        budget.calls = index;
        let result = if depth > limit {
            Err(Error::Recursion(limit))
        } else if let Some((span, rules)) = definition.as_mut() {
            budget
                .charge(interior(rules)?.len() + args.len())
                .and_then(|()| matcher::Rules::compile(std::mem::take(rules), span.edition))
                .and_then(|program| program.expand(args, (self.slot(), index), budget))
        } else if self.observed
            && matches!(
                name.as_str(),
                "cfg_select" | "crate::cfg_select" | "core::cfg_select" | "std::cfg_select"
            )
        {
            self.select(id, site, index, budget)
        } else if self.observed && site.eager() {
            self.observe(site, head, args, budget, round)
        } else {
            builtin(&name, args, head, (self.slot(), index), &self.input, budget)
        };
        let mut matched = match result {
            Ok(m) => m,
            Err(Error::MatcherLimit {
                round, calls, tokens, ..
            }) => {
                return Err(Error::MatcherLimit {
                    site: Some(location),
                    round,
                    calls,
                    tokens,
                });
            }
            Err(e @ (Error::Limit | Error::Cancelled)) => return Err(e),
            Err(reason) => {
                round.gaps.push(Gap {
                    site: Some(location),
                    output: Some((site.file, site.range.clone())),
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
                    output: Some((site.file, site.range.clone())),
                    name,
                    reason: Error::Syntax(error.reason),
                });
                return Ok(());
            }
            for open in [true, false] {
                let mut p = Piece::marker(head, Invisible::Expression, open);
                p.derive((self.slot(), index), 0, &[], None);
                budget.emit(&p)?;
                if open {
                    matched.output.insert(0, p)
                } else {
                    matched.output.push(p)
                }
            }
        }
        // An item invocation can introduce a textual binding. An attribute argument cannot.
        let mut nesting = 0usize;
        for token in &matched.output {
            if token.open() {
                nesting += 1
            }
            if token.close() {
                nesting = nesting.checked_sub(1).ok_or(Error::Definition)?
            }
            if token.text() == "macro_export" {
                round.rescan.insert(0);
                break;
            }
            if nesting == 0
                && (matches!(token.text(), "macro_rules" | "use") || site.form == Form::Item && token.text() == "!")
                || token.text() == "macro_use"
            {
                round.rescan.insert(site.scope);
            }
        }
        let def_span = definition.as_ref().map(|(span, _)| span.clone());
        let anchor = self.anchor(site, head);
        let operands = if definition.is_none() && site.eager() {
            args.iter()
                .filter_map(|p| p.step.as_ref())
                .filter(|s| s.unit == self.slot() && Some(s.call) != parent)
                .map(|s| s.call)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        } else {
            Vec::new()
        };
        let call = Call {
            operands,
            observation: matched.observation,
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
            range: site.range.clone(),
            output: matched.output,
        });
        round.pending.push(call);
        Ok(())
    }

    fn select(&self, file: usize, site: &Site<'_>, call: usize, budget: &mut Budget) -> Result<matcher::Match, Error> {
        let mut output = Vec::new();
        if let Some(group) = collect::select(site.node, self.input.cfg).ok_or(Error::Configuration)? {
            let pieces = self.pieces(file, group)?;
            for (slot, p) in interior(&pieces)?.iter().enumerate() {
                let mut token = p.clone();
                token.derive((self.slot(), call), slot, &[], Some("branch"));
                budget.emit(&token)?;
                output.push(token);
            }
        }
        Ok(matcher::Match {
            arm: 0,
            captures: Vec::new(),
            output,
            observation: None,
        })
    }

    fn loaded(&self) -> Loaded<'_> {
        Loaded::read(&self.root, &self.input, !self.observed, |path| {
            let Some(file) = self.files.get(path) else {
                return Ok(None);
            };
            if let Some(error) = file.failure {
                return Err(error);
            }
            Ok(match self.streams.get(&file.id) {
                Some(stream) => Some(stream.buffer.items()),
                None => file.revision.as_ref().map(rsc_syntax::ParseRevision::snapshot),
            })
        })
    }

    /// Resolve the final token streams with the existing module and visibility owners.
    pub fn facts(&self) -> Crate<'_> {
        let mut facts = Crate::from_loaded(self.loaded(), &self.input, Some(self));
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
        let mut next = Expanded::new(&self.unit, &self.root, self.input);
        next.links = self.links.clone();
        next.env = self.env.clone();
        next.observed = self.observed;
        next.expand(
            |p| {
                if p == path {
                    Ok(Some(bytes))
                } else {
                    self.file_read(p).unwrap_or(Err(Failure::Unsupported))
                }
            },
            None,
            cancel,
        )
    }

    fn file_error(&self, path: &str) -> Error {
        self.files
            .get(path)
            .and_then(|f| f.failure)
            .map_or_else(|| Error::Missing(path.into()), |e| Error::Observation(path.into(), e))
    }

    /// A file observation. An outer `None` means that this view never requested the file.
    pub fn file_read(&self, path: &str) -> Option<Read<&'s [u8]>> {
        let file = self.files.get(path)?;
        Some(file.failure.map_or(Ok(file.source), Err))
    }

    /// A compilation environment observation. An outer `None` means that the name was not observed.
    pub fn env_read(&self, name: &str) -> Option<Read<&'s str>> {
        self.env.get(name).copied()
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
    call: (usize, usize),
    input: &Input<'_>,
    budget: &mut Budget,
) -> Result<matcher::Match, Error> {
    let mut out = head.clone();
    match name {
        "stringify" => {
            // Keep spelling observations even when the input came through an invisible group.
            let words: Vec<_> = args.iter().filter(|p| p.invisible.is_none()).collect();
            let text = match words.as_slice() {
                [p] if matches!(p.kind, Kind::Keyword | Kind::Ident | Kind::RawIdent | Kind::Literal(_)) => {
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
        observation: None,
        arm: 0,
        captures: Vec::new(),
        output: vec![out],
    })
}
