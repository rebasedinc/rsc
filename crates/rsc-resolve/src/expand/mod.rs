//! Expansion in immutable project views. Each round uses the module loader and import resolver.

mod assertion;
mod format;
mod matcher;
mod observations;
mod origins;
mod project;

pub(crate) use project::{Address, Links};
pub use project::{Binding, Failure, Host, Link, Project, Read, Role, Unit};

use crate::{Crate, Input, Loaded, collect};
pub use origins::{Anchor, Call, Capture, Contribution, Definition, Observation, Occurrence, Step};
use origins::{File, Piece, Stream, word};
use rsc_syntax::stream::{Fragment, Invisible, Spacing, Span};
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
    pub path: Range<usize>,
    pub range: Range<usize>,
    /// The call with the attributes of its statement or item.
    pub replaced: Range<usize>,
    /// The output ends its last expression, because another statement follows without a semicolon.
    pub ended: bool,
    pub scope: usize,
    pub form: Form,
    pub textual: Option<usize>,
    pub parts: Vec<&'t str>,
    pub global: bool,
    pub owners: Vec<&'t str>,
}

impl<'t> Site<'t> {
    // A source-only request may have no library interface for the default prelude.
    fn fallback(&self, prelude: bool) -> Option<&'t str> {
        match self.parts.as_slice() {
            ["crate" | "core" | "std", "cfg_select"] => Some("cfg_select"),
            [name]
                if !self.global
                    && prelude
                    && (eager(name)
                        || matches!(
                            *name,
                            "stringify" | "cfg" | "cfg_select" | "line" | "column" | "file" | "module_path"
                        )) =>
            {
                Some(name)
            }
            _ => None,
        }
    }
}

fn eager(name: &str) -> bool {
    matches!(
        name,
        "include" | "include_bytes" | "include_str" | "env" | "option_env" | "concat"
    )
}

// Only the format string of these operations is eager.
fn formats(name: &str) -> bool {
    matches!(name, "format_args" | "const_format_args" | "format_args_nl")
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
    site: Option<Span>,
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
        self.steps = self.steps.checked_sub(n).ok_or_else(|| Error::MatcherLimit {
            site: self.site.clone(),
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

// Definition indices in the local model can change after each round. A dependency
// interface stays fixed. A local range is valid only until its stream changes.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
enum RuleKey {
    Local { file: usize, start: usize, end: usize },
    Imported(Address),
}

#[derive(Clone, Debug)]
struct RuleSource {
    kind: collect::Macro,
    tokens: Vec<Piece>,
}

struct Compiled {
    span: Span,
    transparency: collect::Transparency,
    edition: Option<rsc_syntax::Edition>,
    imported: Option<Address>,
    rules: Result<matcher::Rules, Error>,
    // Reuse only a declarative refusal, with this exact definition, call stream,
    // grammar and recursion limit. Host reads and unresolved names never enter here.
    refused: BTreeMap<(usize, usize, usize, Form, usize), Error>,
}

enum Callee<'a> {
    Rules(&'a mut Compiled),
    // The operation and the unit of its declaration. `$crate` in the result names that unit.
    // A declaration without `edition_panic` gives its edition to each panic call of its expansion.
    Builtin(&'a str, usize, Option<rsc_syntax::Edition>),
}

#[derive(Default)]
struct Matches {
    rules: BTreeMap<RuleKey, Compiled>,
}

impl Matches {
    fn get(
        &mut self,
        key: RuleKey,
        budget: &mut Budget,
        load: impl FnOnce() -> Result<(Span, RuleSource), Error>,
    ) -> Result<&mut Compiled, Error> {
        use std::collections::btree_map::Entry;
        match self.rules.entry(key) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => {
                let (span, source) = load()?;
                budget.charge(interior(&source.tokens)?.len())?;
                let transparency = source.kind.transparency;
                let edition = (!source.kind.edition_panic).then_some(span.edition);
                let rules = matcher::Rules::compile(source, span.edition);
                Ok(entry.insert(Compiled {
                    span,
                    transparency,
                    edition,
                    imported: match key {
                        RuleKey::Local { .. } => None,
                        RuleKey::Imported(address) => Some(address),
                    },
                    rules,
                    refused: BTreeMap::new(),
                }))
            }
        }
    }

    fn invalidate(&mut self, changes: &BTreeMap<usize, Vec<Change>>) {
        self.rules.retain(|key, definition| {
            if let RuleKey::Local { file, .. } = key
                && changes.contains_key(file)
            {
                return false;
            }
            definition.refused.retain(|(file, ..), _| !changes.contains_key(file));
            true
        });
    }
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
    recursion_limit: usize,
}

impl Round {
    fn complete(&self) -> bool {
        self.changes.is_empty() && self.files.is_empty() && self.env.is_empty()
    }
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
        // Each distinct option comes from this unit's bounded source or output.
        // Keep an unknown answer distinct from false. Drop all answers after this read.
        let options = std::cell::RefCell::new(BTreeMap::new());
        let cfg = |key: &str, value: Option<&str>| {
            *options
                .borrow_mut()
                .entry((key.to_owned(), value.map(str::to_owned)))
                .or_insert_with(|| (self.input.cfg)(key, value))
        };
        let input = Input {
            cfg: &cfg,
            ..self.input
        };
        self.observed |= host.is_some();
        let mut budget = Budget {
            cancel: &cancel,
            site: None,
            ceiling: 0,
            steps: 1 << 24,
            calls: 0,
            round: 0,
            tokens: 0,
            bytes: 64 << 20,
        };
        let mut matches = Matches::default();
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
            budget.ceiling = source_tokens.saturating_mul(64).min(4_194_304);
            let round = self.round(&loaded, &input, &mut budget, &mut matches)?;
            if round.complete() {
                drop(loaded);
                self.gaps = round.gaps;
                self.invalidate_duplicates();
                if cancel() {
                    return Err(Error::Cancelled);
                }
                return Ok(self);
            }
            matches.invalidate(&round.changes);
            // Only the first change of a file reads its source tokens. Each later change moves its stream.
            let mut updates = Vec::new();
            for (id, edits) in round.changes {
                let mut source = Vec::new();
                if !self.streams.contains_key(&id) {
                    let mut trees = loaded.files.iter();
                    let (_, tree) = trees
                        .find(|(path, _)| self.files[path].id == id)
                        .ok_or(Error::Definition)?;
                    source = origins::physical(self.slot(), id, tree.root())?;
                }
                updates.push((id, source, edits));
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
            for (id, source, edits) in updates {
                let stream = Stream::replace(self.streams.remove(&id), source, input.edition, edits)?;
                self.streams.insert(id, stream);
            }
        }
        Err(Error::RoundLimit)
    }

    pub(crate) fn opaque(&self, mut context: usize) -> Option<usize> {
        let limit = context;
        for _ in 0..limit {
            let call = self.calls.get(context.checked_sub(1)?)?;
            if call.transparency == collect::Transparency::Opaque {
                return Some(context);
            }
            context = call.site.context;
        }
        None
    }

    // Captures keep their context through forwarding. Only template names can use the
    // definition's scope. Local definition indices can change when a round adds items.
    fn lookup(
        &self,
        model: &collect::Model<'_>,
        path: &str,
        range: Range<usize>,
        caller: usize,
    ) -> Result<(usize, crate::resolve::Origin), Error> {
        let mut origin = crate::resolve::Origin::default();
        let Some(stream) = self.streams.get(&self.files[path].id) else {
            return Ok((caller, origin));
        };
        let mut words = stream.pieces[stream.buffer.indices(range)]
            .iter()
            .filter(|p| matches!(p.kind, Kind::Ident | Kind::RawIdent | Kind::Keyword));
        let Some(first) = words.next() else {
            return Ok((caller, origin));
        };
        origin.root = first.crate_root().filter(|&s| s != self.slot());
        let Some(mark) = self.opaque(first.span.context) else {
            return Ok((caller, origin));
        };
        origin.marked = Some((caller, mark));
        let same = words
            .next_back()
            .is_none_or(|p| self.opaque(p.span.context) == Some(mark));
        let call = &self.calls[mark - 1];
        if let Some(address) = call.imported {
            let module = self.links.parent(address).ok_or(Error::Definition)?;
            origin.module = Some(module);
            origin.access = same.then_some(module);
            return Ok((caller, origin));
        }
        let def = call.definition.as_ref().ok_or(Error::Definition)?;
        let scope = *model
            .definitions
            .get(&(def.unit, def.file, def.range.start, def.context))
            .ok_or(Error::Definition)?;
        origin.local_access = (!same).then_some(caller);
        Ok((scope, origin))
    }

    // Use the same textual and path lookup for expansion and for calls left in the syntax tree.
    fn macro_binding<'t>(
        &self,
        loaded: &Loaded<'_>,
        model: &collect::Model<'t>,
        site: &Site<'t>,
    ) -> Result<Address, Error> {
        let path = &loaded.files[site.file].0;
        let (scope, origin) = self.lookup(model, path, site.path.clone(), site.scope)?;
        if !site.global
            && let [name] = site.parts.as_slice()
        {
            let mut names = model.textual_in(site.textual, name, origin.marked.map(|(_, mark)| mark));
            if let Some(def) = names.next() {
                // A generated definition cannot displace a name from another expansion at an authored call.
                // An authored declaration can shadow either one.
                let context = |d: usize| {
                    let item = &model.defs[d];
                    self.span(self.files[&loaded.files[item.file].0].id, item.node).context
                };
                if let Some(previous) = names.next()
                    && let current = context(def)
                    && current != 0
                    && current != self.site_span(self.files[path].id, site).context
                    && current != context(previous)
                {
                    return Err(Error::Ambiguous);
                }
                return Ok(Address { unit: self.slot(), def });
            }
        }
        model.bound(scope, &site.parts, site.global, crate::Namespace::Macro, origin)
    }

    fn rule_tokens(&self, file: usize, def: &collect::Def<'_>) -> Result<RuleSource, Error> {
        let collect::DefKind::Macro(kind) = def.kind else {
            return Err(Error::Definition);
        };
        let mut groups = def.node.child_nodes().filter(|n| n.kind() == N::TokenTree);
        let mut tokens = self.pieces(file, groups.next().ok_or(Error::Definition)?)?;
        if let Some(body) = groups.next() {
            tokens.extend(self.pieces(file, body)?);
        }
        Ok(RuleSource { kind, tokens })
    }

    fn round(
        &self,
        loaded: &Loaded<'_>,
        input: &Input<'_>,
        budget: &mut Budget,
        matches: &mut Matches,
    ) -> Result<Round, Error> {
        let mut round = Round {
            recursion_limit: loaded
                .files
                .first()
                .and_then(|(_, t)| recursion_limit(t.root()))
                .unwrap_or(128),
            ..Round::default()
        };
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
        // A round reads only the macros and the modules of the model.
        let model = loaded.model(input, true, Some(self), false);
        for &(file, node, name) in &model.attributes {
            let id = self.files[&loaded.files[file].0].id;
            round.gaps.push(Gap {
                site: Some(self.span(id, node)),
                output: None,
                name: name.to_owned(),
                reason: Error::Unsupported(name.to_owned()),
            });
        }
        let mut closed = BTreeMap::new();
        for outer in &model.sites {
            let mut site = outer;
            if !round.rescan.is_empty()
                && std::iter::successors(Some(site.scope), |&s| model.scopes[s].parent)
                    .take(model.scopes.len())
                    .any(|s| round.rescan.contains(&s))
            {
                continue;
            }
            if (budget.cancel)() {
                return Err(Error::Cancelled);
            }
            budget.site = None;
            budget.calls = self.calls.len() + round.pending.len();
            budget.charge(1)?;
            if budget.calls + round.gaps.len() >= 65_536 {
                return Err(Error::Limit);
            }
            let path = &loaded.files[site.file].0;
            let id = self.files[path].id;
            let item = |d: usize| {
                let def = &model.defs[d];
                (self.files[&loaded.files[def.file].0].id, def.node)
            };
            let mut operand;
            let mut remaining = collect::DEPTH;
            let (definition, operation) = loop {
                let resolved = self.macro_binding(loaded, &model, site);
                let operation = match &resolved {
                    Ok(address) if address.unit == self.slot() => model.builtins.get(&address.def).map(|&op| {
                        let (file, node) = item(address.def);
                        (op, model.panic_edition(address.def, self.span(file, node).edition))
                    }),
                    Ok(address) => self.links.builtin(*address),
                    Err(Error::Unresolved(_)) => {
                        let prelude = model.library.is_some() && model.preludes.is_empty();
                        site.fallback(prelude).map(|op| (op, None))
                    }
                    _ => None,
                };
                // Only the selected operation can request an eager operand. An alias can hide its name.
                let invisible = |at: usize| {
                    let stream = self.streams.get(&id);
                    stream.is_some_and(|s| {
                        s.pieces[s.buffer.indices(at..at + 1)]
                            .iter()
                            .any(|p| p.invisible.is_some())
                    })
                };
                if let Some((op, _)) = operation
                    && (self.observed && eager(op) || formats(op))
                    && let Some(child) = site.operand(site.group, formats(op), &invisible)
                {
                    remaining = remaining.checked_sub(1).ok_or(Error::Limit)?;
                    operand = child;
                    site = &operand;
                    continue;
                }
                break (resolved, operation);
            };
            let location = self.site_span(id, site);
            budget.site = Some(location.clone());
            let gap = |reason| Gap {
                site: Some(location.clone()),
                output: Some((site.file, site.range.clone())),
                name: site.parts.join("::"),
                reason,
            };
            let callee = match definition {
                _ if let Some((op, edition)) = operation => Callee::Builtin(
                    op,
                    definition.as_ref().map_or_else(|_| self.slot(), |address| address.unit),
                    edition,
                ),
                Ok(addr) if addr.unit == self.slot() => {
                    let (file, node) = item(addr.def);
                    let Range { start, end } = node.range();
                    Callee::Rules(matches.get(RuleKey::Local { file, start, end }, budget, || {
                        Ok((self.span(file, node), self.rule_tokens(file, &model.defs[addr.def])?))
                    })?)
                }
                Ok(addr) => Callee::Rules(matches.get(RuleKey::Imported(addr), budget, || {
                    let (span, source) = self.links.rules(addr)?;
                    let mut source = source.clone();
                    // rustc checks metavariable syntax again when it loads an exported rule.
                    let gates = &mut source.kind.features;
                    gates.macro_metavar_expr &= model.features.contains("macro_metavar_expr");
                    gates.macro_metavar_expr_concat &= model.features.contains("macro_metavar_expr_concat");
                    Ok((span.clone(), source))
                })?),
                Err(Error::Unresolved(_)) => {
                    round.gaps.push(gap(Error::Unresolved(site.parts.join("::"))));
                    continue;
                }
                Err(reason) => {
                    round.gaps.push(gap(reason));
                    continue;
                }
            };
            let call = (id, site.range.start, site.range.end, site.form, round.recursion_limit);
            if let Callee::Rules(def) = &callee
                && let Some(reason) = def.refused.get(&call)
            {
                round.gaps.push(gap(reason.clone()));
                continue;
            }
            let gaps = round.gaps.len();
            self.invoke((id, site), &callee, input, &model.features, budget, &mut round)?;
            if let Some(gap) = round.gaps.get(gaps) {
                if let Callee::Rules(def) = callee {
                    def.refused.insert(call, gap.reason.clone());
                }
                continue;
            }
            let change = round
                .changes
                .get(&id)
                .and_then(|edits| edits.last())
                .ok_or(Error::Definition)?;
            let local = definition
                .ok()
                .filter(|addr| addr.unit == self.slot())
                .map(|addr| addr.def);
            if let Some(scope) = rescan(&model, site, local, &change.output, &mut closed)? {
                round.rescan.insert(scope);
            }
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
        // A later expansion can discard a captured item. Only the final configured tree owns its gate.
        if round.complete() {
            for (file, (path, tree)) in loaded.files.iter().enumerate() {
                let mut conditions = None;
                for d in tree.diagnostics() {
                    let Some(feature) = d.post_expansion_feature() else {
                        continue;
                    };
                    if model.features.contains(feature) {
                        continue;
                    }
                    let inactive = conditions.get_or_insert_with(|| collect::conditions(tree, input.cfg));
                    budget.charge(inactive.len() + 1)?;
                    if inactive.iter().any(|(r, _)| r.contains(&d.range.start)) {
                        continue;
                    }
                    round.gaps.push(Gap {
                        site: Some(self.span_at(self.files[path].id, tree.root(), d.range.clone())),
                        output: Some((file, d.range.clone())),
                        name: feature.to_owned(),
                        reason: Error::Feature(feature),
                    });
                }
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
                    // The source of the crate does not contain the import of its prelude.
                    let written = import.def != 0;
                    round.gaps.push(Gap {
                        site: written.then(|| self.span(id, def.node)),
                        output: written.then(|| (def.file, def.node.range())),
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
        (id, site): (usize, &Site<'_>),
        callee: &Callee<'_>,
        input: &Input<'_>,
        features: &BTreeSet<&str>,
        budget: &mut Budget,
        round: &mut Round,
    ) -> Result<(), Error> {
        let at = self.pieces_at(id, site.node, site.path.clone())?;
        let group = self.pieces(id, site.group)?;
        let Some(head) = at.first() else {
            return Err(Error::Definition);
        };
        let name = site.parts.join("::");
        let parent = head.step.as_ref().map(|s| s.call);
        let depth = parent.map_or(1, |p| self.calls[p].depth + 1);
        let location = budget.site.clone().ok_or(Error::Definition)?;
        let args = interior(&group)?;
        let index = budget.calls;
        let result = match callee {
            _ if depth > round.recursion_limit => Err(Error::Recursion(round.recursion_limit)),
            Callee::Rules(def) => def.rules.as_ref().map_err(Clone::clone).and_then(|rules| {
                budget.charge(args.len())?;
                rules.expand(args, (self.slot(), index), features, budget)
            }),
            Callee::Builtin("cfg_select", ..) if self.observed => self.select(args, site.form, index, input, budget),
            Callee::Builtin("assert", unit, _) => self.assert(args, head, (self.slot(), index), *unit, input, budget),
            Callee::Builtin(op @ ("core_panic" | "std_panic" | "unreachable"), unit, _) => {
                let name = self.panic_name(*op == "unreachable", head, input.edition);
                assertion::panic(name, args, head, (self.slot(), index), *unit, budget)
            }
            Callee::Builtin(op, ..) if formats(op) => {
                let newline = *op == "format_args_nl";
                self.format(newline, args, head, (self.slot(), index), input, budget)
            }
            Callee::Builtin(op, ..) if self.observed && eager(op) => {
                self.observe(op, site.form, head, args, budget, round)
            }
            Callee::Builtin(op, ..) => builtin(op, args, head, (self.slot(), index), input, budget),
        };
        let mut matched = match result {
            Ok(m) => m,
            Err(e @ (Error::Limit | Error::Cancelled | Error::MatcherLimit { .. })) => return Err(e),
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
            let buffer = origins::buffer(&matched.output, input.edition)?;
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
        if site.ended && matched.output.last().is_some_and(|p| p.text() != ";") {
            let (kind, spacing) = (Kind::Punct(b';'), Spacing::Alone);
            let end = assertion::Part::Word(kind, ";", spacing, Contribution::Boundary);
            let end = assertion::write(vec![end], head, (self.slot(), index), budget)?;
            matched.output.extend(end.output);
        }
        let (def_span, arm, transparency, imported, edition) = match callee {
            Callee::Rules(def) => (
                Some(def.span.clone()),
                Some(matched.arm),
                def.transparency,
                def.imported,
                def.edition,
            ),
            Callee::Builtin(_, _, edition) => (None, None, collect::Transparency::SemiOpaque, None, *edition),
        };
        let anchor = self.anchor(site, head);
        let operands = if matches!(callee, Callee::Builtin(op, ..) if eager(op)) {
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
        if arm.is_none() {
            matched
                .combinations
                .extend(args.iter().enumerate().filter_map(|(input, p)| {
                    Some(origins::Combination {
                        input,
                        previous: Some(p.combined(self.slot())?),
                        result: None,
                    })
                }));
        }
        let call = Call {
            combinations: matched.combinations.into_boxed_slice(),
            transparency,
            imported,
            operands,
            observation: matched.observation,
            includes_source: matches!(callee, Callee::Builtin("include", ..)),
            anchor: Some(anchor),
            site: location,
            definition: def_span,
            depth,
            edition,
            parent,
            name,
            form: site.form,
            arm,
            captures: matched.captures,
            inputs: args.iter().map(|p| p.span.clone()).collect(),
        };
        round.changes.entry(id).or_default().push(Change {
            range: site.replaced.clone(),
            output: matched.output,
        });
        round.pending.push(call);
        Ok(())
    }

    fn select(
        &self,
        args: &[Piece],
        form: Form,
        call: usize,
        input: &Input<'_>,
        budget: &mut Budget,
    ) -> Result<matcher::Match, Error> {
        budget.charge(args.len())?;
        let selected = select_branch(args, form, input.edition, input.cfg)?;
        // The branch is one capture. Each token keeps its span and earlier substitutions.
        let slot = selected.start;
        let mut output = args[selected].to_vec();
        for token in &mut output {
            token.derive((self.slot(), call), slot, &[], Some("branch"));
            budget.emit(token)?;
        }
        Ok(matcher::Match {
            arm: 0,
            captures: Vec::new(),
            combinations: Vec::new(),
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

// A declarative macro can only forward tokens or take them from its template.
// An argument with a call or a binding can change the effect of a template.
// `extern` binds a name only before `crate`. A template can take that word from a capture.
fn scope_token(text: &str, next: &str) -> bool {
    match text {
        "extern" => matches!(next, "crate" | "$"),
        _ => matches!(
            text,
            "!" | "use" | "macro" | "macro_rules" | "macro_use" | "macro_export" | "mod"
        ),
    }
}

fn unique_macro<'t>(model: &collect::Model<'t>, scope: Option<usize>, owner: usize, name: &'t str) -> Option<usize> {
    let item = &model.defs[owner];
    let collect::DefKind::Macro(kind) = item.kind else {
        return None;
    };
    let def = if kind.transparency == collect::Transparency::Opaque {
        // A literal helper in an opaque template must name an item at the definition.
        // Imports and implicit names need the next round's namespace tables.
        let collect::Decl::Def(d) = model.first(item.at, name, crate::Namespace::Macro, None)? else {
            return None;
        };
        d
    } else {
        let mut names = model.textual(scope, name);
        let d = names.next()?;
        if names.next().is_some() {
            return None;
        }
        d
    };
    (!model.builtins.contains_key(&def)).then_some(def)
}

// Check all arms, including recursive helpers, in each template's scope.
// Only a literal, unqualified call with no call inside its arguments can continue
// the proof. A dynamic name, path, unknown binding or other use of `!` stops it.
fn closed_rules(model: &collect::Model<'_>, scope: Option<usize>, root: usize) -> bool {
    let mut pending = vec![root];
    let mut seen = BTreeSet::from([root]);
    // Each definition enters the work list at most once.
    while let Some(def) = pending.pop() {
        let Some(body) = model.defs[def]
            .node
            .child_nodes()
            .filter(|n| n.kind() == N::TokenTree)
            .last()
        else {
            return false;
        };
        let words = collect::tokens(body);
        let mut argument = 0usize;
        let mut words_iter = words.iter().enumerate();
        while let Some((i, &(text, _))) = words_iter.next() {
            if argument > 0 {
                match text {
                    "(" | "[" | "{" => argument += 1,
                    ")" | "]" | "}" => argument -= 1,
                    _ => {}
                }
            }
            if text == "!" {
                if argument != 0
                    || i < 2
                    || !matches!(words[i - 2].0, "{" | "(" | ";" | "}")
                    || !matches!(words_iter.next(), Some((_, ("{" | "(" | "[", _))))
                {
                    return false;
                }
                let Some(child) = unique_macro(model, scope, def, words[i - 1].0) else {
                    return false;
                };
                if seen.insert(child) {
                    pending.push(child);
                }
                argument = 1;
            } else if scope_token(text, words.get(i + 1).map_or("", |t| t.0)) {
                return false;
            }
        }
    }
    true
}

fn rescan(
    model: &collect::Model<'_>,
    site: &Site<'_>,
    local: Option<usize>,
    output: &[Piece],
    closed: &mut BTreeMap<(Option<usize>, usize), bool>,
) -> Result<Option<usize>, Error> {
    let mut nesting = 0usize;
    // The input of a call can reach the scope of its siblings. The body of an item cannot.
    let mut input = false;
    let mut child = false;
    let mut uncertain = false;
    let mut binding = false;
    for (i, token) in output.iter().enumerate() {
        // A captured item stays a sibling.
        let item = matches!(
            token.invisible,
            Some((Invisible::MetaVar(Fragment::Item | Fragment::Stmt), _))
        );
        if token.open() && !item {
            if nesting == 0 {
                input = i > 0 && output[i - 1].text() == "!";
            }
            nesting += 1;
        }
        if token.close() && !item {
            nesting = nesting.checked_sub(1).ok_or(Error::Definition)?;
        }
        match token.text() {
            "macro_export" => return Ok(Some(0)),
            "macro_use" => binding = true,
            "use" | "macro_rules" | "macro" if nesting == 0 => binding = true,
            "!" if nesting == 0 && site.form == Form::Item => {
                child = true;
                if uncertain || i == 0 || i > 1 && output[i - 2].text() == ":" {
                    uncertain = true;
                    continue;
                }
                let helper = &output[i - 1];
                let target = local
                    .filter(|_| {
                        helper
                            .step
                            .as_ref()
                            .is_some_and(|s| s.contribution == Contribution::Definition)
                    })
                    .and_then(|owner| unique_macro(model, site.textual, owner, helper.text()));
                uncertain = target.is_none_or(|d| {
                    !*closed
                        .entry((site.textual, d))
                        .or_insert_with(|| closed_rules(model, site.textual, d))
                });
            }
            text if nesting > 0 && input && scope_token(text, word(output, i + 1)) => uncertain = true,
            _ => {}
        }
    }
    Ok((binding || child && uncertain).then_some(site.scope))
}

/// The structural loader can add only a written item group. Keep its original file coordinates.
pub(crate) fn selected_item<'t>(group: SyntaxNode<'t>, cfg: collect::Cfg<'_>) -> Option<SyntaxNode<'t>> {
    let mut pieces = origins::physical(0, 0, group).ok()?;
    pieces.retain(|p| !p.trivia());
    let args = interior(&pieces).ok()?;
    let selected = select_branch(args, Form::Item, group.edition(), cfg).ok()?;
    let open = args.get(selected.start.checked_sub(1)?)?;
    group.child_nodes().find(|n| n.range().start == open.span.range.start)
}

fn select_branch(
    args: &[Piece],
    form: Form,
    edition: rsc_syntax::Edition,
    cfg: collect::Cfg<'_>,
) -> Result<Range<usize>, Error> {
    let context = match form {
        Form::Item => Fragment::Item,
        Form::Statement => Fragment::Stmt,
        Form::Expression => Fragment::Expr,
        Form::Type => Fragment::Ty,
        Form::Pattern => Fragment::Pat,
    };
    let buffer = origins::buffer(args, edition)?;
    let mut selected = None;
    for arm in buffer.cfg_select(context).map_err(|e| Error::Syntax(e.reason))? {
        let words: Vec<_> = args[arm.predicate]
            .iter()
            .filter(|p| p.invisible.is_none())
            .map(|p| (p.text(), p.kind))
            .collect();
        let active = if matches!(words.as_slice(), [("_", _)]) {
            Some(true)
        } else {
            let cfg: collect::Cfg<'_> = if selected.is_none() { cfg } else { &|_, _| None };
            collect::predicate(&words, cfg, 0).map_err(Error::Syntax)?
        };
        if selected.is_none() && active.ok_or(Error::Configuration)? {
            selected = Some(arm.body);
        }
    }
    selected.ok_or(Error::NoMatch)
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
                [p] if matches!(
                    p.kind,
                    Kind::Keyword | Kind::Ident | Kind::RawIdent | Kind::Punct(b'_') | Kind::Literal(_)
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
            out.spelling = Arc::from(observations::quoted(&text)?);
        }
        "cfg" => {
            let words: Vec<_> = args.iter().map(|p| (p.text(), p.kind)).collect();
            let on = collect::predicate(&words, input.cfg, 0)
                .map_err(Error::Syntax)?
                .ok_or(Error::Configuration)?;
            out.kind = Kind::Keyword;
            out.spelling = Arc::from(if on { "true" } else { "false" });
        }
        _ => return Err(Error::Unsupported(name.to_owned())),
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
        combinations: Vec::new(),
        output: vec![out],
    })
}
