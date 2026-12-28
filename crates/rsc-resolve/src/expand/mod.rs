//! Expansion in immutable project views. Each round uses the module loader and import resolver.
//! A round reads the output of a call at once, as rustc does. Only a new file, import or host input needs the next round.

mod arguments;
mod assertion;
mod foreign;
mod format;
mod matcher;
mod observations;
mod origins;
mod project;

pub use foreign::{Foreign, Outside};
pub(crate) use project::{Address, Links};
pub use project::{Binding, Failure, Host, Link, Project, Read, Role, Unit};

use crate::{Crate, Input, Loaded, collect};
pub use origins::{
    Anchor, Arena, Call, Capture, Contribution, Definition, Observation, Occurrence, Span, Step, Tokens,
};
use origins::{Caller, File, OUTPUT, Output, Piece, Stream, word};
use rsc_syntax::stream::{Fragment, Invisible, Spacing};
use rsc_syntax::{Kind, Literal, NodeKind as N, ParseError, SyntaxNode};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

/// The output directory of the build script of a crate in each path that [`Expanded::read`] loads. The host knows the
/// directory. No path of the host then gets into the result.
pub const OUT_DIR: &str = "$OUT_DIR";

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

impl Form {
    fn grammar(self) -> Fragment {
        match self {
            Self::Item => Fragment::Item,
            Self::Statement => Fragment::Stmt,
            Self::Expression => Fragment::Expr,
            Self::Type => Fragment::Ty,
            Self::Pattern => Fragment::Pat,
        }
    }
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
    /// The place in the textual scope for the macros of the output.
    pub binds: Option<usize>,
    /// The trait or implementation that holds the call, and the scope of a trait.
    pub member: Option<(usize, Option<usize>)>,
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
    /// The tokens of each source file and of the rules of each macro of another crate. They bound the output.
    sources: usize,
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
            .filter(|&n| n <= self.sources.saturating_mul(64).min(4_194_304))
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
    traced: bool,
    root: String,
    input: Input<'s>,
    files: BTreeMap<String, File<'s>>,
    /// The path of each file that an `include!` reads, by its number.
    included: BTreeMap<usize, String>,
    streams: BTreeMap<usize, Stream>,
    calls: Vec<Call>,
    /// The calls of the running round. A complete view has none.
    round: Arena<Output>,
    gaps: Vec<Gap>,
    /// The path of each import that names a macro of another crate and nothing else.
    macros: BTreeSet<String>,
}

/// An expansion that keeps how each token came from its source. A check does not pay for these chains.
#[derive(Debug)]
pub struct Traced<'s>(Expanded<'s>);

impl<'s> std::ops::Deref for Traced<'s> {
    type Target = Expanded<'s>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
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
    rules: matcher::Rules,
}

type Definitions = BTreeMap<Address, Result<Compiled, Error>>;

enum Callee<'a> {
    Rules(Address, &'a Compiled),
    // The operation and the unit of its declaration. `$crate` in the result names that unit.
    // A declaration without `edition_panic` gives its edition to each panic call of its expansion.
    Builtin(&'a str, usize, Option<rsc_syntax::Edition>),
    // An operation that reads the value of its operands, and then a file or a variable.
    Eager(&'a str),
}

#[derive(Default)]
struct Round {
    edits: origins::Edits,
    files: BTreeMap<String, bool>,
    env: BTreeSet<String>,
    gaps: Vec<Gap>,
    macros: BTreeSet<String>,
    recursion_limit: usize,
}

impl Round {
    fn complete(&self) -> bool {
        self.edits.is_empty() && self.files.is_empty() && self.env.is_empty()
    }
}

impl<'s> Expanded<'s> {
    /// Expand the active calls of the macros of the crate and of those that `outside` gives, and each `include!`. Use a
    /// distinct unit for each package, target, role and configuration slot. Keep the configuration and source revisions
    /// fixed for the request.
    ///
    /// # Errors
    /// Cancellation or a request limit discards the view. Other unavailable operations appear in the gaps.
    pub fn read(
        unit: &str,
        root: &str,
        input: Input<'s>,
        outside: &dyn Outside,
        load: impl FnMut(&str) -> Option<&'s [u8]>,
        cancel: impl Fn() -> bool,
    ) -> Result<Self, Error> {
        let mut load = load;
        let mut view = Self::new(unit, root, input, false);
        view.env.insert("OUT_DIR".into(), Ok(Some(OUT_DIR)));
        view.expand(|p| Ok(load(p)), None, outside, cancel)
    }

    fn new(unit: &str, root: &str, input: Input<'s>, traced: bool) -> Self {
        Self {
            unit: unit.to_owned(),
            links: Links::default(),
            env: BTreeMap::new(),
            observed: false,
            traced,
            root: root.to_owned(),
            input,
            files: BTreeMap::new(),
            included: BTreeMap::new(),
            streams: BTreeMap::new(),
            calls: Vec::new(),
            round: Arena::default(),
            gaps: Vec::new(),
            macros: BTreeSet::new(),
        }
    }

    fn expand(
        mut self,
        mut load: impl FnMut(&str) -> Read<&'s [u8]>,
        host: Option<&dyn Host<'s>>,
        outside: &dyn Outside,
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
            sources: 0,
            steps: 1 << 24,
            calls: 0,
            round: 0,
            tokens: 0,
            bytes: 64 << 20,
        };
        let mut definitions = BTreeMap::new();
        let mut source_bytes = 0usize;
        for iteration in 1..=256 {
            budget.round = iteration;
            if cancel() {
                return Err(Error::Cancelled);
            }
            let mut modules = BTreeSet::new();
            let mut duplicate = None;
            let tree = |path: &str| {
                let id = self.files.len();
                let file = self
                    .files
                    .entry(path.to_owned())
                    .or_insert_with(|| File::read(id, load(path)));
                if let Some(error) = file.failure {
                    return Err(error);
                }
                if file.source.is_some() && !modules.insert(file.id) {
                    duplicate = Some(path.to_owned());
                    return Ok(None);
                }
                if let Some(stream) = self.streams.get(&file.id) {
                    return Ok(stream.buffer.tree().map(|tree| (file.id, tree)));
                }
                let Some(source) = file.source else { return Ok(None) };
                if !file.counted {
                    source_bytes = source_bytes.saturating_add(source.len());
                    if source_bytes > 64 << 20 {
                        return Ok(None);
                    }
                }
                let tree = file
                    .tree
                    .get_or_insert_with(|| rsc_syntax::parse(source, input.edition).shared())
                    .clone();
                if !file.counted {
                    budget.sources += tree.root().tokens().count();
                    file.counted = true;
                }
                Ok(Some((file.id, tree)))
            };
            let included = origins::included(&self.streams, &self.included);
            let loaded = Loaded::read(&self.root, &input, !self.observed, tree, included);
            if source_bytes > 64 << 20 {
                return Err(Error::Limit);
            }
            if let Some(path) = duplicate {
                return Err(Error::Unsupported(format!("multiple inclusions of {path}")));
            }
            // The definitions of the crate change with each round.
            definitions.retain(|address: &Address, _| address.unit == foreign::UNIT);
            let round = self.round(&loaded, &input, outside, &mut definitions, &mut budget)?;
            if round.complete() {
                drop(loaded);
                (self.gaps, self.macros) = (round.gaps, round.macros);
                self.invalidate_duplicates();
                self.open(input.cfg);
                if cancel() {
                    return Err(Error::Cancelled);
                }
                return Ok(self);
            }
            // Only the first change of a file reads its source tokens. Each later change moves its stream.
            let mut sources = BTreeMap::new();
            for (path, tree) in &loaded.files {
                let id = self.files[path].id;
                if round.edits.contains_key(&id) && !self.streams.contains_key(&id) && !sources.contains_key(&id) {
                    sources.insert(id, origins::physical(self.slot(), id, tree.root())?);
                }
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
                        budget.sources += rsc_syntax::lex(bytes, input.edition).count();
                        self.included.insert(id, path.clone());
                    }
                    file.counted = true;
                }
                self.files.insert(path, file);
            }
            self.splice(round.edits, sources)?;
        }
        Err(Error::RoundLimit)
    }

    /// Give each source file without an expansion the arguments of the standard macros. The two views of the crate share
    /// its tree.
    fn open(&mut self, cfg: collect::Cfg<'_>) {
        let trees = || self.files.values().filter_map(|file| file.tree.as_ref());
        let own: BTreeSet<_> = trees().flat_map(|tree| collect::macros(tree, cfg)).collect();
        for file in self
            .files
            .values_mut()
            .filter(|file| !self.streams.contains_key(&file.id))
        {
            let open = |tree: rsc_syntax::SyntaxTree<'s>| tree.open(|name| !own.contains(name), &[]).shared();
            file.tree = file.tree.take().map(open);
        }
    }

    /// The number of a tree in a model as the number of its tokens. The output of a call has the same number in both.
    pub(crate) fn id(&self, files: &[(String, rsc_syntax::SyntaxTree<'_>)], file: usize) -> usize {
        files.get(file).map_or(file, |(path, _)| self.files[path].id)
    }

    /// The structural loader selects the branches of `cfg_if!` and `cfg_select!`.
    pub(crate) fn structural(&self) -> bool {
        !self.observed
    }

    fn call(&self, index: usize) -> Option<&Call> {
        match index.checked_sub(self.calls.len()) {
            None => self.calls.get(index),
            Some(index) => Some(&self.round.get(index)?.call),
        }
    }

    fn stream(&self, id: usize) -> Option<&Stream> {
        match id.checked_sub(OUTPUT) {
            None => self.streams.get(&id),
            Some(index) => Some(&self.round.get(index)?.stream),
        }
    }

    /// The mark of the name at a byte of a tree. Only an opaque template gives one.
    pub(crate) fn mark(&self, id: usize, at: usize) -> Option<usize> {
        self.opaque(self.token(id, at)?.context as usize)
    }

    fn opaque(&self, mut context: usize) -> Option<usize> {
        let limit = context;
        for _ in 0..limit {
            let call = self.call(context.checked_sub(1)?)?;
            if call.transparency == collect::Transparency::Opaque {
                return Some(context);
            }
            context = call.site.context;
        }
        None
    }

    /// The place in the source that gives a token: its own place, or that of the call whose expansion holds it. A call has
    /// a larger number than the call around it, so the walk ends.
    pub fn outer<'a>(&'a self, mut place: &'a Span) -> Option<&'a Span> {
        while let Some(call) = place.context.checked_sub(1) {
            place = &self.call(call)?.site;
        }
        Some(place)
    }

    /// Whether the code of a context comes from the expansion `outer`, or from an expansion in it.
    fn within(&self, context: usize, outer: usize) -> bool {
        let parent = |c: &usize| Some(self.call(c.checked_sub(1)?)?.site.context);
        std::iter::successors(Some(context), parent)
            .take(context + 1)
            .any(|c| c == outer)
    }

    // Captures keep their context through forwarding. Only template names can use the
    // definition's scope. Local definition indices can change when a round adds items.
    fn lookup(
        &self,
        model: &collect::Model<'_>,
        id: usize,
        range: Range<usize>,
        caller: usize,
    ) -> Result<(usize, crate::resolve::Origin), Error> {
        let mut origin = crate::resolve::Origin::default();
        let Some(stream) = self.stream(id) else {
            return Ok((caller, origin));
        };
        let mut words = stream.pieces[stream.buffer.indices(range)]
            .iter()
            .filter(|p| matches!(p.kind, Kind::Ident | Kind::RawIdent | Kind::Keyword));
        let Some(first) = words.next() else {
            return Ok((caller, origin));
        };
        origin.root = first.crate_root().filter(|&s| s != self.slot());
        let Some(mark) = self.opaque(first.context as usize) else {
            return Ok((caller, origin));
        };
        origin.marked = Some((caller, mark));
        let same = words
            .next_back()
            .is_none_or(|p| self.opaque(p.context as usize) == Some(mark));
        let call = self.call(mark - 1).ok_or(Error::Definition)?;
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
        let id = self.id(&loaded.files, site.file);
        let (scope, origin) = self.lookup(model, id, site.path.clone(), site.scope)?;
        if !site.global
            && let [name] = site.parts.as_slice()
        {
            let mut names = model.textual_in(site.textual, name, origin.marked.map(|(_, mark)| mark));
            if let Some(def) = names.next() {
                let context = |d: usize| {
                    let item = &model.defs[d];
                    self.span(self.id(&loaded.files, item.file), item.node).context
                };
                // The definition of an expansion cannot hide an older one from code outside of that expansion.
                let own = context(def);
                let outside = |c: usize| !self.within(c, own);
                if own != 0 && outside(self.site_span(id, site).context) && names.any(|d| outside(context(d))) {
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
        let mut tokens = self.pieces(file, groups.next().ok_or(Error::Definition)?)?.into_owned();
        if let Some(body) = groups.next() {
            tokens.extend_from_slice(&self.pieces(file, body)?);
        }
        Ok(RuleSource { kind, tokens })
    }

    fn round(
        &self,
        loaded: &Loaded<'_>,
        input: &Input<'_>,
        outside: &dyn Outside,
        definitions: &mut Definitions,
        budget: &mut Budget,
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
        let trees = Arena::default();
        let mut collector = loaded.collect(input, true, Some(self));
        // A round reads only the macros and the modules of the model.
        collector.model.resolve_imports(false);
        for &(file, node, name) in &collector.model.attributes {
            round.gaps.push(Gap {
                site: Some(self.span(self.id(&loaded.files, file), node)),
                output: None,
                name: name.to_owned(),
                reason: Error::Unsupported(name.to_owned()),
            });
        }
        let mut outputs = 0;
        let mut sites = std::mem::take(&mut collector.model.sites);
        sites.reverse();
        // The first call of the source is the last one here. The calls in an output come before the calls after it.
        while let Some(mut site) = sites.pop() {
            if (budget.cancel)() {
                return Err(Error::Cancelled);
            }
            budget.site = None;
            budget.calls = self.calls.len() + outputs;
            budget.charge(1)?;
            if budget.calls + round.gaps.len() >= 65_536 {
                return Err(Error::Limit);
            }
            let id = self.id(&loaded.files, site.file);
            collector.model.settle(site.textual);
            let features = &collector.model.features;
            let output = self
                .callee(loaded, &collector.model, &mut site, outside, definitions, budget)
                .and_then(|callee| self.invoke((id, &site), &callee, input, features, budget, &mut round));
            match output {
                Ok(output) => {
                    let output = self.round.set(outputs, output)?;
                    let edits = round.edits.entry(id).or_default();
                    edits.push((site.replaced.clone(), outputs));
                    if let Some(tree) = output.stream.buffer.tree() {
                        collector.output(&site, OUTPUT + outputs, trees.set(outputs, tree)?.root());
                    }
                    outputs += 1;
                    if collector.unread {
                        break;
                    }
                    sites.extend(std::mem::take(&mut collector.model.sites).into_iter().rev());
                }
                Err(e @ (Error::Limit | Error::Cancelled | Error::MatcherLimit { .. })) => return Err(e),
                Err(reason) => round.gaps.push(Gap {
                    site: Some(self.site_span(id, &site)),
                    output: Some((site.file, site.range)),
                    name: site.parts.join("::"),
                    reason,
                }),
            }
        }
        // The next round reads each file again. Only the last round reports what is missing.
        if !round.complete() {
            return Ok(round);
        }
        let model = collector.finish();
        round.macros = model.outside_names().filter(|path| outside.only_macro(path)).collect();
        // A later expansion can discard a captured item. Only the final configured tree owns its gate.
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
                    // The source of the crate does not contain the import of its prelude.
                    let written = import.def != 0;
                    round.gaps.push(Gap {
                        site: written.then(|| self.span(self.id(&loaded.files, def.file), def.node)),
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

    /// The macro that a call names. An eager operand of a compiler operation takes the place of the call.
    fn callee<'a, 't>(
        &'a self,
        loaded: &Loaded<'_>,
        model: &'a collect::Model<'t>,
        site: &mut Site<'t>,
        outside: &dyn Outside,
        definitions: &'a mut Definitions,
        budget: &mut Budget,
    ) -> Result<Callee<'a>, Error> {
        let id = self.id(&loaded.files, site.file);
        let mut eagerly = self.observed;
        for _ in 0..collect::DEPTH {
            let mut resolved = self.macro_binding(loaded, model, site);
            let mut foreign = None;
            if let Err(Error::Unresolved(_)) = resolved {
                let (scope, _) = self.lookup(model, id, site.path.clone(), site.scope)?;
                let paths = model.outside(scope, &site.parts, site.global);
                foreign = paths.iter().find_map(|path| outside.macro_at(path));
                resolved = foreign.as_ref().map(Foreign::address).map_or(resolved, Ok);
            }
            let operation = match &resolved {
                Ok(address) if address.unit == self.slot() => model.builtins.get(&address.def).map(|&op| {
                    let def = &model.defs[address.def];
                    let edition = self.span(self.id(&loaded.files, def.file), def.node).edition;
                    (op, model.panic_edition(address.def, edition))
                }),
                Ok(address) => self.links.builtin(*address),
                Err(Error::Unresolved(_)) => {
                    let prelude = model.library.is_some() && model.preludes.is_empty();
                    site.fallback(prelude).map(|op| (op, None))
                }
                _ => None,
            };
            let Some((op, edition)) = operation else {
                let address = resolved?;
                let compiled: &'a Result<_, _> = definitions
                    .entry(address)
                    .or_insert_with(|| self.compile(loaded, model, address, foreign.as_ref(), budget));
                return match compiled {
                    Ok(rules) => Ok(Callee::Rules(address, rules)),
                    Err(error) => Err(error.clone()),
                };
            };
            // Only the selected operation can request an eager operand. An alias can hide its name. Without a host, only
            // the source that `include!` adds is of interest.
            eagerly |= op == "include";
            let eager = eagerly && eager(op);
            let invisible = |at: usize| self.token(id, at).is_some_and(|p| p.invisible.is_some());
            if (eager || formats(op))
                && let Some(operand) = site.operand(site.group, formats(op), &invisible)
            {
                *site = operand;
                continue;
            }
            if eager {
                return Ok(Callee::Eager(op));
            }
            let unit = resolved.map_or_else(|_| self.slot(), |address| address.unit);
            return Ok(Callee::Builtin(op, unit, edition));
        }
        Err(Error::Limit)
    }

    fn compile(
        &self,
        loaded: &Loaded<'_>,
        model: &collect::Model<'_>,
        address: Address,
        foreign: Option<&Foreign<'_>>,
        budget: &mut Budget,
    ) -> Result<Compiled, Error> {
        let (span, source) = if let Some(foreign) = foreign {
            let (span, source) = foreign.source()?;
            budget.sources += source.tokens.len();
            (span, source)
        } else if address.unit == self.slot() {
            let def = &model.defs[address.def];
            let id = self.id(&loaded.files, def.file);
            (self.span(id, def.node), self.rule_tokens(id, def)?)
        } else {
            let (span, source) = self.links.rules(address)?;
            let mut source = source.clone();
            // rustc checks metavariable syntax again when it loads an exported rule.
            let gates = &mut source.kind.features;
            gates.macro_metavar_expr &= model.features.contains("macro_metavar_expr");
            gates.macro_metavar_expr_concat &= model.features.contains("macro_metavar_expr_concat");
            (span.clone(), source)
        };
        budget.charge(source.tokens.len())?;
        Ok(Compiled {
            transparency: source.kind.transparency,
            edition: (!source.kind.edition_panic).then_some(span.edition),
            rules: matcher::Rules::compile(source, span.edition)?,
            span,
        })
    }

    fn invoke(
        &self,
        (id, site): (usize, &Site<'_>),
        callee: &Callee<'_>,
        input: &Input<'_>,
        features: &BTreeSet<&str>,
        budget: &mut Budget,
        round: &mut Round,
    ) -> Result<Output, Error> {
        let at = self.pieces_at(id, site.node, site.path.clone())?;
        let group = self.pieces(id, site.group)?;
        let head = at.first().ok_or(Error::Definition)?;
        let location = self.site_span(id, site);
        budget.site = Some(location.clone());
        let parent = head.step.as_ref().map(|s| s.call);
        let depth = parent.and_then(|p| self.call(p)).map_or(1, |call| call.depth + 1);
        if depth > round.recursion_limit {
            return Err(Error::Recursion(round.recursion_limit));
        }
        let args = interior(&group)?;
        let call = &Caller::new(self.slot(), budget.calls, self.traced);
        let mut matched = match callee {
            Callee::Rules(_, definition) => {
                budget.charge(args.len())?;
                definition.rules.expand(args, call, features, budget)
            }
            Callee::Builtin("cfg_select", ..) => self.select(args, site.form, call, input, budget),
            Callee::Builtin("assert", unit, _) => self.assert(args, head, call, *unit, input, budget),
            Callee::Builtin(op @ ("core_panic" | "std_panic" | "unreachable"), unit, _) => {
                let name = self.panic_name(*op == "unreachable", head, input.edition);
                assertion::panic(name, args, head, call, *unit, budget)
            }
            Callee::Builtin(op, ..) if formats(op) => {
                self.format(*op == "format_args_nl", args, head, call, input, budget)
            }
            Callee::Eager(op) => self.observe(op, site.form, head, args, budget, round),
            Callee::Builtin(op, ..) => builtin(op, args, head, call, input, budget),
        }?;
        if site.ended && matched.output.last().is_some_and(|p| p.text() != ";") {
            let (kind, spacing) = (Kind::Punct(b';'), Spacing::Alone);
            let end = assertion::Part::Word(kind, ";", spacing, Contribution::Boundary);
            matched
                .output
                .extend(assertion::write(vec![end], head, call, budget)?.output);
        }
        // Only these words can add a call, or a name for a later call.
        let adds = |p: &Piece| matches!(p.text(), "!" | "macro" | "use" | "extern" | "mod");
        let read = site.form == Form::Expression || matched.output.iter().any(adds);
        let stream = Stream::new(matched.output, input.edition, read.then(|| site.form.grammar()))?;
        let mut group = None;
        if site.form == Form::Expression {
            let tree = stream.buffer.tree().ok_or(Error::Definition)?;
            if let Some(error) = tree.diagnostics().iter().find(|d| d.rejects_parse()) {
                return Err(Error::Syntax(error.reason));
            }
            let markers =
                [true, false].map(|open| Piece::marker(head, Invisible::Expression, open).derived(call, 0, &[], None));
            markers.iter().try_for_each(|marker| budget.emit(marker))?;
            group = Some(markers);
        }
        let (definition, transparency, imported, edition) = match callee {
            Callee::Rules(address, def) => (
                Some(def.span.clone()),
                def.transparency,
                Some(*address).filter(|address| address.unit != self.slot()),
                def.edition,
            ),
            Callee::Builtin(_, _, edition) => (None, collect::Transparency::SemiOpaque, None, *edition),
            Callee::Eager(_) => (None, collect::Transparency::SemiOpaque, None, None),
        };
        let arm = definition.is_some().then_some(matched.arm);
        let operands = if self.traced && matches!(callee, Callee::Eager(_)) {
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
        if self.traced && arm.is_none() {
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
            includes_source: matches!(callee, Callee::Eager("include")),
            anchor: self.traced.then(|| self.anchor(site, head)),
            site: location,
            definition,
            depth,
            edition,
            parent,
            name: site.parts.join("::"),
            form: site.form,
            arm,
            captures: matched.captures,
            inputs: args.iter().filter(|_| self.traced).map(Piece::span).collect(),
        };
        Ok(Output { call, stream, group })
    }

    fn select(
        &self,
        args: &[Piece],
        form: Form,
        call: &Caller,
        input: &Input<'_>,
        budget: &mut Budget,
    ) -> Result<matcher::Match, Error> {
        budget.charge(args.len())?;
        let selected = select_branch(args, form, input.edition, input.cfg)?;
        // The branch is one capture. Each token keeps its span and earlier substitutions.
        let slot = selected.start;
        let branch = args[selected].iter();
        let output: Vec<_> = branch
            .map(|token| token.derived(call, slot, &[], Some("branch")))
            .collect();
        output.iter().try_for_each(|token| budget.emit(token))?;
        Ok(matcher::Match {
            arm: 0,
            captures: Vec::new(),
            combinations: Vec::new(),
            output,
            observation: None,
        })
    }

    // The files after the expansion, or as the source writes them.
    fn loaded(&self, written: bool) -> Loaded<'_> {
        let tree = |path: &str| {
            let Some(file) = self.files.get(path) else {
                return Ok(None);
            };
            if let Some(error) = file.failure {
                return Err(error);
            }
            let tree = match self.streams.get(&file.id).filter(|_| !written) {
                Some(stream) => stream.buffer.tree(),
                None => file.tree.clone(),
            };
            Ok(tree.map(|tree| (file.id, tree)))
        };
        let included = origins::included(&self.streams, &self.included);
        let included = |id, byte| included(id, byte).filter(|_| !written);
        Loaded::read(&self.root, &self.input, written || !self.observed, tree, included)
    }

    /// Resolve the final token streams with the existing module owner. [`Expanded::written`] gives the effective
    /// visibility.
    pub fn facts(&self) -> Crate<'_> {
        let mut facts = Crate::from_loaded(self.loaded(false), &self.input, Some(self), |_| &[]);
        if !self.gaps.is_empty() {
            facts.partial.get_or_insert("expansion");
        }
        facts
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

impl<'s> Traced<'s> {
    /// As [`Expanded::read`].
    ///
    /// # Errors
    /// As [`Expanded::read`].
    pub fn read(
        unit: &str,
        root: &str,
        input: Input<'s>,
        load: impl FnMut(&str) -> Option<&'s [u8]>,
        cancel: impl Fn() -> bool,
    ) -> Result<Self, Error> {
        let mut load = load;
        let view = Expanded::new(unit, root, input, true);
        view.expand(|p| Ok(load(p)), None, &(), cancel).map(Self)
    }

    /// Recompute a candidate from exactly this view. No new host read can enter the comparison.
    ///
    /// # Errors
    /// Return the refusal of the new view or a missing input.
    pub fn revised<'a>(&'a self, path: &str, bytes: &'a [u8], cancel: impl Fn() -> bool) -> Result<Traced<'a>, Error> {
        if self.source(path).is_none() {
            return Err(Error::Missing(path.to_owned()));
        }
        let mut next = Expanded::new(&self.unit, &self.root, self.input, true);
        next.links = self.links.clone();
        next.env = self.env.clone();
        next.observed = self.observed;
        let load = |p: &str| {
            if p == path {
                Ok(Some(bytes))
            } else {
                self.file_read(p).unwrap_or(Err(Failure::Unsupported))
            }
        };
        next.expand(load, None, &(), cancel).map(Traced)
    }
}

/// The structural loader can add only a written item group. Keep its original file coordinates.
pub(crate) fn selected_item<'t>(group: SyntaxNode<'t>, cfg: collect::Cfg<'_>) -> Option<SyntaxNode<'t>> {
    let pieces = origins::physical(0, 0, group).ok()?;
    let args = interior(&pieces).ok()?;
    let selected = select_branch(args, Form::Item, group.edition(), cfg).ok()?;
    let open = args.get(selected.start.checked_sub(1)?)?;
    group.child_nodes().find(|n| n.range().start == open.start as usize)
}

fn select_branch(
    args: &[Piece],
    form: Form,
    edition: rsc_syntax::Edition,
    cfg: collect::Cfg<'_>,
) -> Result<Range<usize>, Error> {
    let buffer = origins::buffer(args, edition)?;
    let mut selected = None;
    for arm in buffer.cfg_select(form.grammar()).map_err(|e| Error::Syntax(e.reason))? {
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
    call: &Caller,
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
            out.spelling = Rc::from(observations::quoted(&text)?);
        }
        "cfg" => {
            let words: Vec<_> = args.iter().map(|p| (p.text(), p.kind)).collect();
            let on = collect::predicate(&words, input.cfg, 0)
                .map_err(Error::Syntax)?
                .ok_or(Error::Configuration)?;
            out.kind = Kind::Keyword;
            out.spelling = Rc::from(if on { "true" } else { "false" });
        }
        _ => return Err(Error::Unsupported(name.to_owned())),
    }
    let mut out = out.derived(call, 0, &[], None);
    if let Some(step) = out.step.as_mut() {
        Rc::make_mut(step).contribution = Contribution::Combined;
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
