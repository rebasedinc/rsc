//! Private comparisons on active, resolved source. The driver retains all project diagnostics.
//! Only compare complete items with direct, unshadowed names and the selected package limits.
//! The caller verifies standard item identity, primitive operations, captures, effects and adjustments.
//! Skip an item when any of these facts is unknown. Suggestions cannot authorize a write.

mod amounts;
mod arithmetic;
mod bindings;
mod body;
mod booleans;
mod borrows;
mod branches;
mod collections;
mod comparisons;
mod copies;
mod defaults;
mod definitions;
mod disallowed;
mod docs;
mod eager;
mod equal;
mod expressions;
mod external;
mod flow;
mod format;
mod futures;
mod gaps;
mod imports;
mod indexing;
mod iterators;
mod layout;
mod lengths;
mod lets;
mod lifetimes;
mod loops;
mod macros;
mod maps;
mod matches;
mod members;
mod methods;
mod minimum;
mod modules;
mod must_use;
mod numbers;
mod operands;
mod operators;
mod options;
mod package;
mod pairs;
mod parameters;
mod platform;
mod ranges;
mod reachability;
mod recursion;
mod references;
mod repetitions;
mod returns;
mod settings;
mod signatures;
mod spans;
mod spelling;
mod standard;
mod statements;
mod storage;
mod strings;
mod stripping;
mod temporaries;
mod text;
mod traits;
mod units;
mod unwraps;
mod variants;
mod versions;

use super::{
    Change, Cow, Element, Kind, MACHINE, N, PLACEHOLDERS, REVIEW, Range, SourceMatch, SyntaxNode, UNSPECIFIED,
};
use crate::{
    Level,
    catalog::Entry,
    clippy::{Decision, SourcePolicy, binary, config::ClippyConfig},
};
use rsc_analysis::method_name;
use text::{receiver, written};

pub use package::{Found, Package, check_crate};

type Node<'a> = SyntaxNode<'a>;
type Span = Range<usize>;

/// Each group requires the stated facts in addition to the module contract.
#[derive(Clone, Copy, Debug)]
pub enum Group<'a> {
    /// Missing resolution or incomplete input.
    Unknown,
    /// Direct public exports, local trait implementations and concrete byte arrays.
    Signatures,
    /// Direct bindings and the package value of `single-char-binding-names-threshold`.
    Bindings(u64),
    /// Scalar parameters, named constants, standard collections and the minimum Rust 1.x minor version.
    /// Use `u32::MAX` when the package states no version.
    Operators(u32),
    /// Closed local enums, irrefutable bindings, standard guards and the minimum Rust 1.x minor version.
    Patterns(u32),
    /// Standard iterators, slices and simple local control flow.
    Loops,
    /// Standard formatting macros and the macros that `#[clippy::format_args]` marks, with direct arguments.
    Format {
        /// The minimum Rust 1.x minor version. Use `u32::MAX` when the package states no version.
        minor: u32,
        /// The value of `allow-mixed-uninlined-format-args`, `true` by default.
        mixed: bool,
        /// The dependency macros that `#[clippy::format_args]` marks, as `log::info`, by the name of each dependency
        /// in the code. [`format_macros`] reads them from the source of a dependency. A local macro needs no entry.
        macros: &'a [&'a str],
    },
    /// Line and block documentation and the empty lines after an attribute. Supply the resolved include path and text
    /// when available.
    Docs(Option<(&'a str, &'a str)>),
    /// Unsigned shifts, signed remainders and direct floating constants.
    Numbers,
    /// Pure conditions, default integer results, eager values and the minimum Rust 1.x minor version.
    /// Use `u32::MAX` when the package states no version.
    Booleans(u32),
    /// Direct parameter types, immutable borrows and standard pointers.
    Spans,
    /// Flat scopes with local calls and ordinary return positions.
    Statements,
    /// Standard allocations, local values without destructors and no escaping borrows.
    Storage,
    /// Direct local definitions with ordinary visibility, default field values and the minimum Rust 1.x minor version.
    Definitions(u32),
    /// Standard string operations and direct string arguments.
    Strings,
    /// Local names, paths, exports, alias resolution, globs and the selected prelude.
    Imports {
        /// Maximum path segment count.
        limit: usize,
        /// Resolved import path and required local name.
        rename: (&'a str, &'a str),
        /// The external crates of the package, by the names that the code uses. `std`, `core` and `alloc` always count.
        crates: &'a [&'a str],
    },
    /// Token origin, character boundaries, escape spelling, scripts, package thresholds and module ownership.
    Spelling {
        /// Maximum length of a rejected identifier, in characters.
        minimum: usize,
        /// Maximum block depth. Zero disables the check.
        nesting: usize,
        /// Resolved module name and active module root source.
        module: Option<(&'a str, &'a str)>,
        /// The package value of `allowed-idents-below-min-chars`. Clippy has a default list.
        allowed: &'a [&'a str],
    },
    /// Generic declarations, use sites, lifetime elision, where predicates, local trait bounds and capture.
    Lifetimes,
    /// Local implementations, derives, special methods, conversions and effective public API.
    Traits,
    /// Struct fields, constructors, local method reachability, receivers and signatures.
    Members,
    /// Condition identity, comparisons, match coverage, reference bindings and early exits.
    Branches,
    /// Option and result identity, exhaustive patterns, return context, panic behavior and method resolution.
    Options,
    /// Primitive bounds, floating evaluation, saturating operations, nonzero values, inferred type and the minimum Rust
    /// 1.x minor version. Use `u32::MAX` when the package states no version.
    Arithmetic(u32),
    /// Statement position, borrow effects, closures, call identity, target types and field uses.
    Expressions,
    /// Standard collection identity, use order, index arguments, repeated calls and element types.
    Collections,
    /// Source roots, file identities, expansion, includes, imports, macro tokens, module tests and order.
    Modules {
        /// Active relative file paths and contents.
        files: &'a [(&'a str, &'a str)],
        /// Largest permitted include size in bytes.
        limit: usize,
        /// The package value of `standard-macro-braces`: a macro name and its opening delimiter.
        braces: &'a [(&'a str, char)],
        /// The package value of `source-item-ordering`. Clippy checks `enum`, `impl`, `module`, `struct` and `trait`.
        ordering: &'a [&'a str],
    },
    /// The largest accepted cognitive complexity, and the uses that the `disallowed-*` lists of `clippy.toml` forbid.
    Settings(usize),
    /// Coroutine type, suspension points, guards, destructor order, auto traits and reachable calls.
    Futures {
        /// Function names and compiler future sizes in bytes.
        sizes: &'a [(&'a str, u64)],
        /// Smallest reported future size in bytes.
        limit: u64,
        /// The package value of `await-holding-invalid-types`. Clippy has none by default.
        held: &'a [&'a str],
    },
    /// Iterator contracts, item types, control flow, finiteness, method selection and hash traits.
    /// Verify closure captures and expanded control flow before proposing a loop.
    /// The value is the minor version of the minimum supported Rust 1.x release.
    Iterators(u32),
    /// Compiler layout, alignment, size limits, const evaluation, allocation sites, target and drop behavior.
    Layout {
        /// Function names and unoptimized frame sizes in bytes.
        frames: &'a [(&'a str, u64)],
        /// Local and constant array limit in bytes.
        array: u64,
        /// Stack frame limit in bytes.
        stack: u64,
        /// Argument size limit in bytes.
        by_value: u64,
        /// Maximum difference between variant sizes in bytes.
        variant: u64,
    },
    /// Call graph, control flow, effects, constants, panic contexts and actual trait dispatch.
    /// Verify active local functions, exports and test exclusions before counting direct references.
    Flow(&'a [(&'a str, Range<usize>)]),
    /// Use and move analysis, unsizing, type adjustments, interior mutability, captures and binding mode.
    /// Verify that reusing a string allocation has no observable effect.
    Borrows,
    /// Target, ABI, macro expansion, pointer type, validity, initialization, documentation and safety context.
    /// Verify library availability and disjoint, valid pointer operands for replacements.
    Platform,
    /// Package identities, features, derives, macro output and regex grammar.
    External,
    /// Standard I/O, target paths, times, strings, adjustment, effect order and process ownership.
    /// Verify the minimum library version, all static uses and initialization semantics. Supply the minimum Rust 1.x
    /// minor version, or `u32::MAX` when the package states no version.
    Standard,
    /// External macros in resolution order for one module import. Include implicit references.
    Macros(&'a [&'a str]),
    /// Calls of the methods of the standard library and the methods that a type defines. The value is the minor version
    /// of the minimum supported Rust 1.x release.
    Methods(u32),
}

impl Group<'_> {
    // The minimum version of a group that reads one.
    fn minor(&mut self) -> Option<&mut u32> {
        match self {
            Group::Operators(m)
            | Group::Patterns(m)
            | Group::Format { minor: m, .. }
            | Group::Booleans(m)
            | Group::Definitions(m)
            | Group::Arithmetic(m)
            | Group::Iterators(m)
            | Group::Methods(m) => Some(m),
            _ => None,
        }
    }
}

/// A primary diagnostic and all additional source locations in driver order.
#[derive(Debug)]
pub struct Report {
    /// The comparison and any supported proposals.
    pub finding: SourceMatch<'static>,
    /// Other source ranges, including additional primary spans and notes.
    pub locations: Vec<Span>,
    /// All offsets refer to the separately supplied source or macro definition.
    pub included: bool,
    /// The minor number of the Rust 1.x version that this form of the rule needs. [`check_crate`] drops the finding
    /// below that version.
    pub since: u32,
    /// Another definition whose lint level also decides, such as the type of a method: the index of its file and its
    /// offset. [`check_crate`] drops the finding when the rule is off there.
    pub definition: Option<(usize, usize)>,
}

impl Report {
    fn new(rule: &'static str, message: impl Into<Cow<'static, str>>, span: Span) -> Self {
        Self {
            finding: SourceMatch::new(rule, span, message),
            locations: Vec::new(),
            included: false,
            since: 0,
            definition: None,
        }
    }

    fn since(&mut self, minor: u32) -> &mut Self {
        self.since = minor;
        self
    }
    fn also(&mut self, span: Span) -> &mut Self {
        self.locations.push(span);
        self
    }
    fn replace(&mut self, mode: &'static str, value: impl Into<Cow<'static, str>>) {
        self.finding.change = Change::Proposal(mode, value.into());
    }
    fn edit(&mut self, span: Span, mode: &'static str, value: impl Into<String>) {
        self.finding.change = Change::Suggest(span, mode, value.into());
    }
    fn parts(&mut self, mode: &'static str, parts: Vec<(Span, String)>) {
        self.finding.change = Change::Multipart(mode, parts);
    }
    // Each edit is one choice.
    fn alternatives(&mut self, mode: &'static str, choices: Vec<(Span, String)>) {
        self.choices(mode, choices.into_iter().map(|edit| vec![edit]).collect());
    }
    fn choices(&mut self, mode: &'static str, choices: Vec<Vec<(Span, String)>>) {
        self.finding.change = Change::Alternatives(mode, choices);
    }
}

#[derive(Default)]
struct Output(Vec<Report>);

impl Output {
    fn add(&mut self, rule: &'static str, message: impl Into<Cow<'static, str>>, span: Span) -> &mut Report {
        self.0.push(Report::new(rule, message, span));
        self.0.last_mut().expect("just inserted a diagnostic")
    }
}

/// The module facts of one file of a crate. The rules that read exports use them.
#[derive(Clone, Copy, Debug)]
pub struct Exports<'a> {
    facts: &'a rsc_resolve::Crate<'a>,
    file: usize,
    types: Option<&'a rsc_analysis::Types<'a>>,
    levels: Option<Levels<'a>>,
}

// The levels of the rules that another rule reads: the level above the file, and the policy of the file. A rule that the
// crate expects has no level above the file.
#[derive(Clone, Copy, Debug)]
struct Levels<'a> {
    above: &'a [(Entry<'static>, Option<Level>)],
    policy: &'a SourcePolicy<'a>,
}

impl<'a> Exports<'a> {
    /// The facts of the file with this index in `facts`.
    pub fn new(facts: &'a rsc_resolve::Crate<'a>, file: usize) -> Self {
        Self {
            facts,
            file,
            types: None,
            levels: None,
        }
    }

    /// The same facts with the definitions of the crate, which a host builds once for all files.
    #[must_use]
    pub fn with_types(self, types: &'a rsc_analysis::Types<'a>) -> Self {
        Self {
            types: Some(types),
            ..self
        }
    }

    // Whether the level of a rule at a byte of the file is not `allow`. A check of one file has no levels.
    fn on(self, rule: &str, at: usize) -> Option<bool> {
        let levels = self.levels?;
        let (e, above) = levels.above.iter().find(|(e, _)| e.name == rule)?;
        let Some(above) = *above else { return Some(true) };
        let decision = levels.policy.at(at, e.name, e.groups, above)?;
        Some(decision != Decision::Level(Level::Allow))
    }

    // The types of the expressions of a function of the file.
    fn typed(self, f: Node<'_>) -> Option<rsc_analysis::Typed<'a, 'a>> {
        rsc_analysis::Typed::of(self.types?, self.file, &f.range())
    }

    // The types that the syntax of a function of the file states.
    fn declared<'n>(self, root: Node<'n>, f: Node<'n>) -> rsc_analysis::Declared<'n> {
        let locals = rsc_analysis::Locals::in_crate(f, self.facts, self.file);
        rsc_analysis::Declared::of(root, f, locals)
    }

    fn item(self, n: Node<'_>) -> Option<rsc_resolve::Item> {
        self.facts.item(self.file, n)
    }

    // The item of the crate that starts at this byte of a file.
    fn definition(self, file: usize, start: usize) -> Option<Node<'a>> {
        let (_, tree) = self.facts.files().nth(file)?;
        tree.root()
            .descendants()
            .find(|n| n.kind() == N::Item && n.range().start == start)
    }

    // The item that adds the file to the crate, in the tree of another file. The crate root has none.
    fn declaring(self) -> Option<Node<'a>> {
        let (file, start) = self.facts.declaration(self.file)?;
        self.definition(file, start)
    }

    // Whether a `mod` item written `pub` holds the file at some depth.
    pub(super) fn public_module(self) -> bool {
        let Some((file, start)) = self.facts.declaration(self.file) else {
            return false;
        };
        let Some(item) = self.definition(file, start).and_then(|n| self.facts.item(file, n)) else {
            return false;
        };
        let public = |i: rsc_resolve::Item| i.nominal == rsc_resolve::Visibility::Public;
        public(item)
            || std::iter::successors(Some(item.module), |m| self.facts.parent(*m))
                .any(|m| self.facts.module(m).is_some_and(public))
    }

    // The node is active in the configuration of the host. A `cfg` that the host cannot decide counts as inactive.
    fn active(self, n: Node<'_>) -> bool {
        self.facts.active(self.file, &n.range()) == Some(true)
    }

    // Whether the crate root states `#![no_std]`. An attribute that the host cannot decide gives no answer.
    fn no_std(self) -> Option<bool> {
        if let Some(library) = self.facts.library() {
            return Some(library == "core");
        }
        let (_, tree) = self.facts.files().next()?;
        let named: Vec<_> = tree
            .root()
            .child_nodes()
            .filter(|a| a.kind() == N::Attribute && src(*a).starts_with('#') && src(*a).contains("no_std"))
            .collect();
        match named.as_slice() {
            [] => Some(false),
            [a] if src(*a).split_whitespace().collect::<String>() == "#![no_std]" => Some(true),
            _ => None,
        }
    }

    // The names of the local macros that `#[clippy::format_args]` marks, in each file of the crate.
    fn format_macros(self) -> Vec<&'a str> {
        self.facts
            .files()
            .flat_map(|(_, tree)| marked(tree.root(), false))
            .collect()
    }

    // The crates that a `#[macro_use] extern crate` of the crate root names. Their exported macros are in scope in
    // each module.
    fn macro_use(self) -> Vec<&'a str> {
        let Some((_, tree)) = self.facts.files().next() else {
            return Vec::new();
        };
        items(tree.root())
            .filter(|i| {
                word(*i, "extern")
                    && word(*i, "crate")
                    && i.child_nodes()
                        .any(|a| a.kind() == N::Attribute && src(a) == "#[macro_use]")
            })
            .filter_map(name)
            .collect()
    }

    // The source of the crate exports the definition at the re-exported level.
    fn public(self, n: Node<'_>) -> bool {
        self.item(n)
            .and_then(|i| i.effective)
            .is_some_and(|e| e.reexported == rsc_resolve::Visibility::Public)
    }

    /// Whether `#[doc(hidden)]` stands on an item around the `mod` item that adds this file, or with `chain` on any
    /// module above it. rustc merges the attributes of `mod m;` with the inner attributes of `m.rs`.
    fn hidden(self, chain: bool) -> bool {
        if chain {
            self.above(hidden_at)
        } else {
            self.declaring().is_some_and(hidden_item)
        }
    }

    // Whether the test holds for the `mod` item of this file or of a file above it: the root of the file with that item
    // and the offset of the item.
    fn above(self, test: impl Fn(Node<'_>, usize) -> bool) -> bool {
        let mut at = self.facts.declaration(self.file);
        for _ in 0..64 {
            let Some((file, start)) = at else { return false };
            let Some((_, tree)) = self.facts.files().nth(file) else {
                return false;
            };
            if test(tree.root(), start) {
                return true;
            }
            at = self.facts.declaration(file);
        }
        false
    }

    // No source and no macro output can export the definition. Partial facts prove no absence.
    fn private(self, n: Node<'_>) -> bool {
        self.facts.partial().is_none()
            && self.item(n).is_some_and(|i| {
                i.largest
                    .is_none_or(|e| e.reexported != rsc_resolve::Visibility::Public)
            })
    }
}

// The types of the function that a rule reads last. A rule asks for them when the syntax matches.
struct Inferred<'a> {
    exports: Exports<'a>,
    last: Option<(Span, Option<rsc_analysis::Typed<'a, 'a>>)>,
}

impl<'a> Inferred<'a> {
    fn new(exports: Exports<'a>) -> Self {
        Self { exports, last: None }
    }

    fn of(&mut self, f: Node<'_>) -> Option<&rsc_analysis::Typed<'a, 'a>> {
        if self.last.as_ref().is_none_or(|(range, _)| *range != f.range()) {
            self.last = Some((f.range(), self.exports.typed(f)));
        }
        self.last.as_ref()?.1.as_ref()
    }
}

// Whether each part of a type is known.
fn certain(ty: &rsc_analysis::Ty) -> bool {
    use rsc_analysis::Ty;
    match ty {
        Ty::Unknown => false,
        Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => certain(inner),
        Ty::Tuple(parts) | Ty::Std(_, parts) | Ty::Local(_, _, parts) => parts.iter().all(certain),
        Ty::Param(_) => true,
    }
}

/// Compare one resolved group. The caller supplies uniform effective levels for this input.
/// The file counts as the root of a crate. Resolve policy before choosing between competing diagnostics.
///
/// # Errors
/// Return the source range for invalid UTF-8.
pub fn check(
    root: SyntaxNode<'_>,
    group: Group<'_>,
    enabled: impl Fn(&'static str) -> bool,
) -> Result<Vec<Report>, Range<usize>> {
    check_with(root, group, enabled, None)
}

/// The names of the macros that `#[clippy::format_args]` marks in one source file of a dependency: each `macro_rules!`
/// item with `#[macro_export]`. The pinned driver treats a call of such a macro as a call of `format_args!`. A file
/// that does not name the attribute is not parsed.
#[must_use]
pub fn format_macros(source: &[u8]) -> Vec<String> {
    const MARK: &[u8] = b"clippy::format_args";
    if !source.windows(MARK.len()).any(|w| w == MARK) {
        return Vec::new();
    }
    let tree = rsc_syntax::parse(source, rsc_syntax::Edition::E2021);
    marked(tree.root(), true).into_iter().map(str::to_owned).collect()
}

// The names of the `macro_rules!` items of a file that `#[clippy::format_args]` marks. With `exported`, only those with
// `#[macro_export]`, which a dependent crate can call.
fn marked(root: Node<'_>, exported: bool) -> Vec<&str> {
    nodes(root, N::Item)
        .filter(|i| name(*i) == Some("macro_rules"))
        .filter(|i| {
            let attrs: Vec<_> = i.child_nodes().filter(|a| a.kind() == N::Attribute).map(src).collect();
            attrs.contains(&"#[clippy::format_args]")
                && (!exported || attrs.iter().any(|a| a.starts_with("#[macro_export")))
        })
        .filter_map(|i| title(i).map(|r| slice(i, r)))
        .collect()
}

/// Compare one resolved group with the module facts of the file. Without them, the file counts as a crate root,
/// and each module file that it declares counts as empty.
///
/// # Errors
/// Return the source range for invalid UTF-8.
pub fn check_with(
    root: SyntaxNode<'_>,
    group: Group<'_>,
    enabled: impl Fn(&'static str) -> bool,
    exports: Option<Exports<'_>>,
) -> Result<Vec<Report>, Range<usize>> {
    check_configured(root, group, enabled, exports, &ClippyConfig::default())
}

/// Compare one resolved group with the module facts of the file and the settings of its `clippy.toml`.
/// A group reads its thresholds from `config`, such as `too-many-arguments-threshold`. The `msrv` of `config` takes
/// precedence over the version that the host passed with the group, as in the pinned driver.
///
/// # Errors
/// Return the source range for invalid UTF-8.
pub fn check_configured(
    root: SyntaxNode<'_>,
    mut group: Group<'_>,
    enabled: impl Fn(&'static str) -> bool,
    exports: Option<Exports<'_>>,
    config: &ClippyConfig,
) -> Result<Vec<Report>, Range<usize>> {
    if let Some(minor) = group.minor() {
        *minor = msrv(config, *minor);
    }
    compare(root, group, enabled, exports, config)
}

// The same comparison for the minimum version of the group.
fn compare(
    root: SyntaxNode<'_>,
    group: Group<'_>,
    enabled: impl Fn(&'static str) -> bool,
    exports: Option<Exports<'_>>,
    config: &ClippyConfig,
) -> Result<Vec<Report>, Range<usize>> {
    str::from_utf8(root.source()).map_err(|_| 0..root.source().len())?;
    let own;
    let exports = match exports {
        Some(exports) => exports,
        None => {
            own = alone(root);
            Exports::new(&own, 0)
        }
    };
    // The rules of these groups read the types of the crate. A host passes them once for all files.
    let types;
    let exports = if exports.types.is_none()
        && matches!(
            group,
            Group::Spans
                | Group::Expressions
                | Group::Booleans(_)
                | Group::Iterators(_)
                | Group::Loops
                | Group::Operators(_)
                | Group::Signatures
                | Group::Platform
                | Group::Patterns(_)
                | Group::Options
                | Group::Collections
                | Group::Numbers
                | Group::Members
                | Group::Definitions(_)
                | Group::Statements
                | Group::Storage
                | Group::Branches
                | Group::Traits
                | Group::Arithmetic(_)
                | Group::Flow(_)
                | Group::Standard
                | Group::Format { .. }
                | Group::Futures { .. }
                | Group::Methods(_)
                | Group::Settings(_)
        ) {
        types = rsc_analysis::Types::new(exports.facts);
        exports.with_types(&types)
    } else {
        exports
    };
    let mut out = Output::default();
    match configure(group, config) {
        Group::Imports { limit, rename, crates } => imports::run(root, &mut out, limit, rename, crates, exports),
        Group::Spelling {
            minimum,
            nesting,
            module,
            allowed,
        } => spelling::run(root, &mut out, [minimum, nesting], module, allowed, &enabled),
        Group::Lifetimes => {
            let api = config.boolean("avoid-breaking-exported-api").unwrap_or(true);
            lifetimes::run(root, &mut out, exports, api);
        }
        Group::Traits => {
            traits::run(root, &mut out);
            pairs::run(root, exports, enabled(pairs::RETURN), &mut out);
        }
        Group::Members => members::run(root, &mut out, exports),
        Group::Branches => branches::run(root, &mut out, exports),
        Group::Options => options::run(root, &mut out, &enabled, exports),
        Group::Arithmetic(minor) => {
            arithmetic::run(root, &mut out, minor, exports);
            operands::run(root, exports, &mut out);
        }
        Group::Expressions => expressions::run(root, &mut out, exports),
        Group::Collections => collections::run(root, exports, &mut out),
        Group::Modules {
            files,
            limit,
            braces,
            ordering,
        } => modules::run(root, &mut out, files, limit, braces, ordering, exports),
        Group::Settings(complexity) => {
            settings::run(root, &mut out, complexity);
            disallowed::run(root, exports, config, &mut out);
        }
        Group::Futures { sizes, limit, held } => futures::run(root, &mut out, sizes, limit, held, exports),
        Group::Iterators(minor) => iterators::run(root, &mut out, minor, exports),
        Group::Layout {
            frames,
            array,
            stack,
            by_value,
            variant,
        } => layout::run(root, &mut out, frames, [array, stack, by_value, variant]),
        Group::Flow(origins) => {
            let unwrap = config
                .strings("may-panic-functions")
                .iter()
                .any(|p| matches!(*p, "std::option::Option::unwrap" | "core::option::Option::unwrap"));
            recursion::run(root, exports, &mut out);
            flow::run(root, &mut out, origins, enabled("clippy::single_call_fn"), unwrap);
        }
        Group::Borrows => borrows::run(root, &mut out, enabled("clippy::ref_patterns")),
        Group::Platform => platform::run(root, &mut out, exports),
        Group::External => external::run(root, &mut out),
        Group::Standard => {
            standard::run(root, exports, &mut out);
            amounts::run(root, exports, &mut out);
            stripping::run(root, exports, &mut out);
        }
        Group::Macros(names) => macros::run(root, &mut out, names),
        Group::Methods(minor) => methods::run(root, exports, config, minor, &mut out),
        Group::Unknown => return Ok(Vec::new()),
        Group::Signatures => signatures::run(
            root,
            &mut out,
            [must_use::REASON, "clippy::must_use_candidate"].map(&enabled),
            exports,
            config,
        ),
        Group::Bindings(limit) => bindings::run(root, limit, &mut out),
        Group::Operators(minor) => operators::run(root, exports, config, minor, &mut out),
        Group::Patterns(minor) => matches::run(root, exports, config, minor, &enabled, &mut out),
        Group::Loops => loops::run(root, &mut out, exports),
        Group::Format { minor, mixed, macros } => format::run(root, &mut out, minor, mixed, macros, exports),
        Group::Docs(include) => {
            docs::run(root, &mut out, include, exports);
            gaps::run(root, exports, &mut out);
        }
        Group::Numbers => numbers::run(root, exports, &mut out),
        Group::Booleans(minor) => booleans::run(root, &mut out, &enabled, minor, exports, config),
        Group::Spans => spans::run(root, &mut out, exports),
        Group::Statements => {
            let grouped = config.boolean("check-grouped-late-init").unwrap_or(true);
            statements::run(root, &mut out, exports, grouped);
        }
        Group::Storage => storage::run(root, &mut out, exports),
        Group::Definitions(minor) => {
            definitions::run(root, &mut out, exports, minor);
            repetitions::run(root, exports, config, &mut out);
        }
        Group::Strings => strings::run(root, &mut out, enabled("clippy::string_add_assign")),
    }
    out.0.retain(|r| enabled(r.finding.rule) && !nested(root, r));
    if !matches!(group, Group::Docs(_)) && out.0.iter().any(|r| !matches!(r.finding.change, Change::None)) {
        let comments: Vec<_> = root
            .tokens()
            .filter_map(|(k, r)| matches!(k, Kind::LineComment(_) | Kind::BlockComment(_)).then_some(r))
            .collect();
        for report in &mut out.0 {
            let hit = &mut report.finding;
            // An edit must not remove a comment. It can move one.
            let lost = |r: &Span, texts: &[&str]| {
                let i = comments.partition_point(|c| c.end <= r.start);
                comments[i..]
                    .iter()
                    .take_while(|c| c.start < r.end)
                    .any(|c| !texts.iter().any(|t| t.contains(slice(root, c.clone()))))
            };
            if match &hit.change {
                Change::Proposal(_, text) => lost(&hit.range, &[text.as_ref()]),
                Change::Suggest(r, _, text) => lost(r, &[text.as_str()]),
                Change::Multipart(_, parts) => {
                    let texts: Vec<_> = parts.iter().map(|(_, t)| t.as_str()).collect();
                    parts.iter().any(|(r, _)| lost(r, &texts))
                }
                Change::Alternatives(_, choices) => choices.iter().flatten().any(|(r, t)| lost(r, &[t.as_str()])),
                _ => false,
            } {
                hit.change = Change::None;
            }
        }
    }
    Ok(out.0)
}

// A setting of `clippy.toml` replaces the threshold that the host passed with the group.
fn configure<'a>(group: Group<'a>, config: &ClippyConfig) -> Group<'a> {
    let set = |key: &str, value: u64| setting(config, key, value);
    let size = |key: &str, value: usize| {
        usize::try_from(set(key, u64::try_from(value).unwrap_or(u64::MAX))).unwrap_or(usize::MAX)
    };
    match group {
        Group::Bindings(limit) => Group::Bindings(set("single-char-binding-names-threshold", limit)),
        Group::Format { minor, mixed, macros } => {
            let key = "allow-mixed-uninlined-format-args";
            Group::Format {
                minor,
                mixed: config.boolean(key).filter(|_| config.sets(key)).unwrap_or(mixed),
                macros,
            }
        }
        Group::Imports { limit, rename, crates } => Group::Imports {
            limit: size("absolute-paths-max-segments", limit),
            rename,
            crates,
        },
        Group::Spelling {
            minimum,
            nesting,
            module,
            allowed,
        } => Group::Spelling {
            minimum: size("min-ident-chars-threshold", minimum),
            nesting: size("excessive-nesting-threshold", nesting),
            module,
            allowed,
        },
        Group::Modules {
            files,
            limit,
            braces,
            ordering,
        } => Group::Modules {
            files,
            limit: size("max-include-file-size", limit),
            braces,
            ordering,
        },
        Group::Settings(complexity) => Group::Settings(size("cognitive-complexity-threshold", complexity)),
        Group::Futures { sizes, limit, held } => Group::Futures {
            sizes,
            limit: set("future-size-threshold", limit),
            held,
        },
        Group::Layout {
            frames,
            array,
            stack,
            by_value,
            variant,
        } => Group::Layout {
            frames,
            array: set("array-size-threshold", array),
            stack: set("stack-size-threshold", stack),
            by_value: set("pass-by-value-size-limit", by_value),
            variant: set("enum-variant-size-threshold", variant),
        },
        other => other,
    }
}

// The integer value of a key that `clippy.toml` sets, else `value`.
fn setting(config: &ClippyConfig, key: &str, value: u64) -> u64 {
    if config.sets(key) {
        config.integer(key).unwrap_or(value)
    } else {
        value
    }
}

// The minor number of the `msrv` of `clippy.toml`, else `minor`.
fn msrv(config: &ClippyConfig, minor: u32) -> u32 {
    config
        .msrv()
        .filter(|v| v[0] == 1)
        .and_then(|v| u32::try_from(v[1]).ok())
        .unwrap_or(minor)
}

// The file alone as the root of a crate: no external crate and no active `cfg` option. Each other module file is empty.
fn alone(root: Node<'_>) -> rsc_resolve::Crate<'_> {
    let source = root.source();
    let input = rsc_resolve::Input {
        edition: root.edition(),
        crates: &[],
        cfg: &|_: &str, _: Option<&str>| Some(false),
    };
    rsc_resolve::Crate::read("lib.rs", &input, &mut |path: &str| {
        Some(if path == "lib.rs" { source } else { b"".as_slice() })
    })
}

/// Compare rustc `unreachable_pub` on one crate. Each report holds the index of its file in the facts.
/// Partial facts give no report.
pub fn unreachable_pub(facts: &rsc_resolve::Crate<'_>) -> Vec<(usize, Report)> {
    reachability::run(facts)
}

fn src(node: Node<'_>) -> &str {
    str::from_utf8(node.text()).expect("validated source")
}
fn slice(node: Node<'_>, span: Span) -> &str {
    str::from_utf8(&node.source()[span]).expect("token boundaries")
}
fn child(n: Node<'_>, k: N) -> Option<Node<'_>> {
    n.child_nodes().find(|c| c.kind() == k)
}
fn first(n: Node<'_>) -> Option<Node<'_>> {
    n.child_nodes().next()
}
fn arg(n: Node<'_>) -> Option<Node<'_>> {
    n.child_nodes().nth(1)
}
fn one(n: Node<'_>) -> Option<Node<'_>> {
    let mut it = n.child_nodes();
    let c = it.next()?;
    it.next().is_none().then_some(c)
}
fn inner(n: Node<'_>) -> Option<Node<'_>> {
    one(n).and_then(one)
}
// The value in parentheses. The tuple `(x,)` keeps its own.
fn bare(n: Node<'_>) -> Node<'_> {
    if n.kind() == N::Aggregate && src(n).starts_with('(') && !word(n, ",") {
        one(n).unwrap_or(n)
    } else {
        n
    }
}
// The value in each level of parentheses.
fn unwrapped(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    // Each step enters a child, so the depth of the tree bounds the loop.
    while bare(n).range() != n.range() {
        n = bare(n);
    }
    n
}
fn op<'a>(n: Node<'a>, symbol: &str) -> Option<(Node<'a>, Node<'a>)> {
    let [a, o, b] = binary(bare(n))?;
    (src(o) == symbol).then_some((a, b))
}
// The value of a block that holds nothing else, through nested blocks.
fn unblocked(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    while n.kind() == N::Block
        && let Some(statement) = one(n).filter(|s| !src(*s).ends_with(';'))
        && let Some(value) = one(statement)
    {
        n = value;
    }
    n
}
fn method<'a>(n: Node<'a>, name: &str) -> Option<Node<'a>> {
    if method_name(n)? == name {
        n.method_receiver()
    } else {
        None
    }
}
fn identifier(n: Node<'_>) -> bool {
    matches!(n.single_token(), Some(Kind::Ident | Kind::RawIdent))
}
// A local, a field chain of one or an integer literal. It has no call, no index and no side effect.
fn place(n: Node<'_>) -> bool {
    n.text()
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
}

// Only two unguarded arms can become a binding with an early exit.
fn option_match<'a>(n: Node<'a>, exit: &str) -> Option<(Node<'a>, Node<'a>, Node<'a>)> {
    let mut parts = n.child_nodes();
    let (value, some, body, none, tail) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let bound = child(some, N::Pattern)?;
    (parts.next().is_none()
        && word(n, "match")
        && identifier(bound)
        && src(some).starts_with("Some(")
        && src(none) == "None"
        && src(tail) == exit)
        .then_some((value, bound, body))
}

fn ident(n: Node<'_>) -> Option<Span> {
    n.children().find_map(|c| match c {
        Element::Token(Kind::Ident, r) => Some(r),
        _ => None,
    })
}
fn name(n: Node<'_>) -> Option<&str> {
    Some(slice(n, ident(n)?))
}
// The name of an item, a field or a variant. `macro_rules` and `union` stand before the name.
fn title(n: Node<'_>) -> Option<Span> {
    let mut names = n.children().filter_map(|c| match c {
        Element::Token(Kind::Ident, r) => Some(r),
        _ => None,
    });
    names.next().and_then(|r| {
        if matches!(slice(n, r.clone()), "macro_rules" | "union") {
            names.next()
        } else {
            Some(r)
        }
    })
}
fn word(n: Node<'_>, w: &str) -> bool {
    n.children().any(|c| match c {
        Element::Token(_, r) => slice(n, r) == w,
        Element::Node(_) => false,
    })
}
/// `#[doc(hidden)]`, also in a list such as `#[doc(hidden, alias = "x")]`.
fn doc_hidden(a: Node<'_>) -> bool {
    let text: String = src(a).chars().filter(|c| !c.is_whitespace()).collect();
    text.strip_prefix("#![")
        .or_else(|| text.strip_prefix("#["))
        .and_then(|t| t.strip_prefix("doc("))
        .and_then(|t| t.strip_suffix(")]"))
        .is_some_and(|list| list.split(',').any(|p| p == "hidden"))
}
fn hidden_item(n: Node<'_>) -> bool {
    n.child_nodes().any(|a| a.kind() == N::Attribute && doc_hidden(a))
}
/// Whether an item that holds the offset carries `#[doc(hidden)]`. The pinned docs pass omits the missing sections of
/// such an item and of each item inside it.
fn hidden_at(root: Node<'_>, at: usize) -> bool {
    root.descendants()
        .any(|n| n.kind() == N::Item && n.range().contains(&at) && hidden_item(n))
}
// A restricted form such as `pub(crate)` never exports the item.
fn exported(n: Node<'_>) -> Option<Node<'_>> {
    child(n, N::Visibility).filter(|v| src(*v) == "pub")
}
// The visibility of a `pub` item that the crate exports.
fn open<'a>(n: Node<'a>, exports: Exports<'_>) -> Option<Node<'a>> {
    exported(n).filter(|_| exports.public(n))
}
// Clippy reports an item without its attributes and documentation.
fn declared(n: Node<'_>) -> Span {
    let r = n.range();
    let start = n.children().find_map(|c| match c {
        Element::Node(v) if v.kind() != N::Attribute => Some(v.range().start),
        Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) | Element::Node(_) => None,
        Element::Token(_, t) => Some(t.start),
    });
    start.unwrap_or(r.start)..r.end
}
// Each name that a pattern binds: the name token and the binding with its `ref` or `mut`.
// A name that starts with an uppercase letter is a constant or a constructor.
fn bound(pattern: Node<'_>) -> Vec<(Span, Node<'_>)> {
    let last = |p: Node<'_>| {
        p.children()
            .filter_map(|c| match c {
                Element::Token(Kind::Ident | Kind::RawIdent, r) => Some(r),
                _ => None,
            })
            .last()
    };
    pattern
        .descendants()
        .filter_map(|p| {
            let head = first(p).filter(|path| path.kind() == N::Path && identifier(*path));
            let token = match p.kind() {
                N::Pattern if first(p).is_none() => last(p).filter(|_| word(p, "mut") || word(p, "ref")),
                N::PatternField if first(p).is_none() => last(p),
                N::Pattern | N::PatternField if arg(p).is_none() || word(p, "@") => head.map(|path| path.range()),
                _ => None,
            }?;
            (!slice(p, token.clone()).starts_with(char::is_uppercase)).then_some((token, p))
        })
        .collect()
}
// The nodes from `root` down to the parent of `n`. The list is empty when `root` does not hold `n`.
fn ancestors<'a>(root: Node<'a>, n: Node<'a>) -> Vec<Node<'a>> {
    let (mut chain, mut at) = (Vec::new(), root);
    while (at.kind(), at.range()) != (n.kind(), n.range()) {
        chain.push(at);
        let Some(next) = at
            .child_nodes()
            .find(|c| c.range().start <= n.range().start && n.range().end <= c.range().end)
        else {
            return Vec::new();
        };
        at = next;
    }
    chain
}
// The range of a loop with its label, and that label. The label is a token of the node around the loop.
fn looped(root: Node<'_>, n: Node<'_>) -> (Span, Option<Span>) {
    let label = ancestors(root, n).last().and_then(|p| {
        p.children()
            .take_while(|c| !matches!(c, Element::Node(c) if c.range() == n.range()))
            .filter_map(|c| match c {
                Element::Token(Kind::Lifetime | Kind::RawLifetime, r) => Some(r),
                _ => None,
            })
            .last()
    });
    let mut span = n.range();
    if let Some(label) = &label {
        span.start = label.start;
    }
    (span, label)
}
fn items(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|c| c.kind() == N::Item)
}
// Each function that no other function contains: free functions, methods and functions of inline modules.
// A scan of a function also reaches each function inside it.
fn functions(root: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    let mut end = 0;
    root.descendants().filter(move |n| {
        let outer = function(*n) && n.range().start >= end;
        if outer {
            end = n.range().end;
        }
        outer
    })
}
// Each top-level item and each function that another item holds, in the order of the source.
// The flag tells a top-level item. Clippy skips a method of a trait implementation for several signature rules.
fn units(root: Node<'_>) -> Vec<(Node<'_>, bool)> {
    let top: Vec<Span> = items(root).map(|i| i.range()).collect();
    let mut all: Vec<_> = items(root).map(|i| (i, true)).collect();
    all.extend(
        functions(root)
            .filter(|f| !top.contains(&f.range()))
            .map(|f| (f, false)),
    );
    all.sort_by_key(|(n, _)| n.range().start);
    all
}
fn params(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|c| c.kind() == N::Parameter)
}
// The declared type of parameter `key`. A binding of the body that shadows it, or a partial walk, gives none.
fn ty<'a>(item: Node<'a>, key: &str) -> Option<&'a str> {
    let p = params(item).find(|p| first(*p).is_some_and(|v| src(v).trim_start_matches("mut ") == key))?;
    let locals = rsc_analysis::Locals::of(item);
    let shadowed = (0..).map_while(|i| locals.get(i)).any(|l| {
        l.kind == rsc_analysis::LocalKind::Binding && item.source().get(l.name.clone()) == Some(key.as_bytes())
    });
    (!shadowed && !locals.partial()).then(|| child(p, N::Type).map(src))?
}
// The target of a reference type, and whether the reference is `&mut`.
fn target(t: &str) -> Option<(&str, bool)> {
    let rest = t.strip_prefix('&')?.trim_start();
    let rest = rest.strip_prefix('\'').map_or(rest, |l| {
        l.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
            .trim_start()
    });
    Some(
        rest.strip_prefix("mut ")
            .map_or((rest, false), |p| (p.trim_start(), true)),
    )
}
fn integer_type(t: &str) -> bool {
    rsc_analysis::INTEGERS.contains(&t)
}
fn standalone(f: Node<'_>, n: Node<'_>) -> bool {
    child(f, N::Block).is_some_and(|body| body.child_nodes().filter_map(one).any(|v| v.range() == n.range()))
}
// The condition, the then block and the `else` part of an `if`. A match arm with a guard also holds `if`, but no block
// follows its condition (heapless, ureq).
fn branches(n: Node<'_>) -> Option<(Node<'_>, Node<'_>, Option<Node<'_>>)> {
    if n.kind() != N::Expression || !word(n, "if") {
        return None;
    }
    let mut it = n.child_nodes();
    Some((one(it.next()?)?, it.next().filter(|b| b.kind() == N::Block)?, it.next()))
}
// Each function with its block, and each constant and static with its value.
fn bodies(root: Node<'_>) -> impl Iterator<Item = (Node<'_>, Node<'_>)> {
    nodes(root, N::Item).filter_map(|item| {
        let body = if function(item) {
            child(item, N::Block)
        } else {
            let value = item.child_nodes().last();
            value.filter(|_| const_context(item) && word(item, "="))
        };
        Some((item, body?))
    })
}
// A const function, a constant, a static or a const block. Only const functions can run in them.
fn const_context(n: Node<'_>) -> bool {
    matches!(n.kind(), N::Item | N::Expression) && (word(n, "const") || word(n, "static"))
}
// An integer literal. A path such as `_0` is no literal (criterion).
fn integer(n: Node<'_>) -> Option<u64> {
    if n.kind() == N::Path {
        return None;
    }
    let s = src(n).replace('_', "");
    if let Some(hex) = s.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse().ok()
    }
}
fn indent(n: Node<'_>) -> &str {
    let before = slice(n, 0..n.range().start);
    let line = before.rsplit('\n').next().unwrap_or_default();
    line.get(..line.len() - line.trim_start().len()).unwrap_or_default()
}

// Restrict subranges to direct tokens or to slices of an already matched syntax node.
fn nodes(n: Node<'_>, kind: N) -> impl Iterator<Item = Node<'_>> {
    n.descendants().filter(move |x| x.kind() == kind)
}
fn fields(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|x| x.kind() == N::Field)
}
fn sub(n: Node<'_>, part: &str) -> Option<Span> {
    let start = n.range().start + src(n).find(part)?;
    Some(start..start + part.len())
}
fn token(n: Node<'_>, text: &str) -> Option<Span> {
    n.tokens().find_map(|(_, r)| (slice(n, r.clone()) == text).then_some(r))
}
/// A macro group whose names are tokens and no nodes.
fn opaque(group: Node<'_>) -> bool {
    let named = |kind| matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword);
    group.child_nodes().all(|n| n.kind() == N::TokenTree) && group.tokens().any(|(kind, _)| named(kind))
}
// Clippy reports the signature of an item without its attributes and documentation.
fn signature(n: Node<'_>) -> Span {
    let r = declared(n);
    let brace = || slice(n, r.clone()).find('{').map_or(r.end, |i| r.start + i);
    let end = child(n, N::Block).map_or_else(brace, |b| b.range().start);
    r.start..r.start + slice(n, r.start..end).trim_end().len()
}
fn tail(n: Node<'_>) -> Option<Node<'_>> {
    child(n, N::Block).and_then(inner)
}
/// The value of a block: its last statement without a semicolon.
fn result(block: Node<'_>) -> Option<Node<'_>> {
    let last = block.child_nodes().last().filter(|s| s.kind() == N::Statement)?;
    let value = last.child_nodes().find(|v| v.kind() != N::Attribute);
    value.filter(|_| !word(last, ";") && !word(last, "let"))
}
fn binding(n: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    if n.kind() != N::Statement || !word(n, "let") || !word(n, "=") {
        return None;
    }
    Some((child(n, N::Pattern)?, n.child_nodes().last()?))
}
fn has_derive(n: Node<'_>, key: &str) -> Option<Span> {
    n.child_nodes()
        .filter(|a| a.kind() == N::Attribute && src(*a).starts_with("#[derive("))
        .find_map(|a| token(a, key))
}
fn symbol(text: &str) -> &str {
    text.strip_prefix("r#").unwrap_or(text)
}

// The path of a name of the standard prelude, below its crate. A primitive type has no module.
fn prelude(name: &str) -> Option<String> {
    let module = match name {
        "ToOwned" => "borrow",
        "Box" => "boxed",
        "Clone" => "clone",
        "Eq" | "Ord" | "PartialEq" | "PartialOrd" => "cmp",
        "AsMut" | "AsRef" | "From" | "Into" | "TryFrom" | "TryInto" => "convert",
        "Default" => "default",
        "Future" | "IntoFuture" => "future",
        "DoubleEndedIterator" | "ExactSizeIterator" | "Extend" | "FromIterator" | "IntoIterator" | "Iterator" => "iter",
        "Copy" | "Send" | "Sized" | "Sync" | "Unpin" => "marker",
        "align_of" | "align_of_val" | "drop" | "size_of" | "size_of_val" => "mem",
        "AsyncFn" | "AsyncFnMut" | "AsyncFnOnce" | "Drop" | "Fn" | "FnMut" | "FnOnce" => "ops",
        "Option" => "option",
        "Result" => "result",
        "String" | "ToString" => "string",
        "Vec" => "vec",
        _ => return rsc_resolve::PRELUDE.contains(&name).then(|| name.to_owned()),
    };
    Some(format!("{module}::{name}"))
}

fn occurrences(n: Node<'_>, part: &str) -> impl Iterator<Item = Span> {
    // Raw and ordinary identifiers can name the same binding. Keep their full ranges for edits.
    let name = symbol(part);
    n.tokens().filter_map(move |(kind, r)| {
        let token = slice(n, r.clone());
        let same = match kind {
            Kind::Ident | Kind::RawIdent => symbol(token) == name,
            _ => token == part,
        };
        same.then_some(r)
    })
}

fn single_use(n: Node<'_>, key: &str) -> Option<Span> {
    let mut uses = occurrences(n, key);
    let first = uses.next()?;
    uses.next().is_none().then_some(first)
}

fn two_uses(n: Node<'_>, key: &str) -> Option<(Span, Span)> {
    let mut uses = occurrences(n, key);
    let pair = (uses.next()?, uses.next()?);
    uses.next().is_none().then_some(pair)
}

fn function(n: Node<'_>) -> bool {
    n.kind() == N::Item && word(n, "fn")
}
// The innermost function of `item` that holds the offset.
fn holder(item: Node<'_>, at: usize) -> Option<Node<'_>> {
    item.descendants()
        .filter(|f| function(*f) && f.range().contains(&at))
        .last()
}
// Whether the evaluation of an expression can have an effect, as the compiler decides for its edits. A call of a
// constructor such as `Some(x)` has none.
fn effects(n: Node<'_>) -> bool {
    match n.kind() {
        N::Path | N::Literal => false,
        N::Prefix => n.child_nodes().last().is_none_or(effects),
        N::Binary => binary(n).is_none_or(|[a, o, b]| match src(o) {
            "as" => effects(a),
            o if o.ends_with('=') && !matches!(o, "==" | "!=" | "<=" | ">=") => true,
            _ => effects(a) || effects(b),
        }),
        N::Postfix if src(n).ends_with(')') => {
            let constructor = first(n).is_some_and(|f| {
                f.kind() == N::Path
                    && src(f)
                        .rsplit("::")
                        .next()
                        .is_some_and(|s| s.starts_with(char::is_uppercase))
            });
            !constructor || n.child_nodes().skip(1).any(effects)
        }
        N::Postfix => src(n).ends_with('?') || word(n, "await") || first(n).is_none_or(effects),
        N::Aggregate => n
            .child_nodes()
            .filter(|c| !matches!(c.kind(), N::Path | N::Field))
            .any(effects),
        _ => true,
    }
}
// A closure or an async block. Its exits stay inside it.
fn closure(n: Node<'_>) -> bool {
    n.kind() == N::Expression
        && n.tokens()
            .next()
            .is_some_and(|(_, r)| matches!(slice(n, r), "|" | "move" | "async"))
}
/// The rules on a macro call that skip a direct argument of another macro.
const CALLS: [&str; 18] = [
    "clippy::assert_is_empty",
    "clippy::assertions_on_result_states",
    "clippy::debug_assert_with_mut_call",
    "clippy::format_in_format_args",
    "clippy::large_include_file",
    "clippy::pointer_format",
    "clippy::print_with_newline",
    "clippy::rc_clone_in_vec_init",
    "clippy::single_range_in_vec_init",
    "clippy::to_string_in_format_args",
    "clippy::uninlined_format_args",
    "clippy::unit_cmp",
    "clippy::unnecessary_debug_formatting",
    "clippy::unnecessary_trailing_comma",
    "clippy::unused_format_specs",
    "clippy::unused_io_amount",
    "clippy::useless_borrows_in_formatting",
    "clippy::write_with_newline",
];
// Whether a report is about a macro call that another macro takes as an argument. The node around that call comes from
// the outer macro, so the driver does not read it as a call. `useless_format` reads it unless the macro borrows it.
fn nested(root: Node<'_>, report: &Report) -> bool {
    let (rule, span) = (report.finding.rule, &report.finding.range);
    if !CALLS.contains(&rule) && rule != "clippy::useless_format" {
        return false;
    }
    let mut chain = vec![root];
    // Each step enters a child, so the depth of the tree bounds the loop.
    while let Some(next) = chain.last().and_then(|n| {
        n.child_nodes()
            .find(|c| c.range().start <= span.start && span.end <= c.range().end)
    }) {
        chain.push(next);
    }
    let call = chain.iter().rposition(|n| called(*n).is_some());
    let above = call.and_then(|i| argument(chain[i], chain[..i].iter().rev().copied()));
    above.is_some_and(|borrowed| borrowed || rule != "clippy::useless_format")
}
/// Whether the macro call that takes `n` as a direct argument borrows it, as `println!` and `assert_eq!` do. `above`
/// gives the nodes around `n` from the inside.
fn argument<'a>(n: Node<'a>, above: impl Iterator<Item = Node<'a>>) -> Option<bool> {
    let mut above = above.filter(|p| bare(*p).range() == p.range());
    let mut parent = above.next()?;
    // A named argument of a format string.
    if op(parent, "=").is_some_and(|(name, _)| identifier(name)) {
        parent = above.next()?;
    }
    let first = first(parent).filter(|_| parent.kind() == N::TokenTree)?;
    Some(match called(above.next()?)? {
        "dbg" | "matches" | "vec" => false,
        "assert" | "debug_assert" | "write" | "writeln" => n.range().start >= first.range().end,
        _ => true,
    })
}
// The last name of the path of the macro that `n` calls.
fn called(n: Node<'_>) -> Option<&str> {
    let path = first(n).filter(|_| n.kind() == N::Expression && child(n, N::TokenTree).is_some())?;
    src(path).rsplit("::").next()
}
fn end_of(n: Node<'_>) -> Span {
    n.range().end..n.range().end
}

// A direct call with a single argument cannot hide another use in the receiver or a sibling argument.
fn passes(call: Node<'_>, value: Node<'_>) -> bool {
    call.kind() == N::Postfix
        && src(call).ends_with(')')
        && first(call).is_some_and(identifier)
        && arg(call).is_some_and(|v| v.range() == value.range())
        && call.child_nodes().nth(2).is_none()
}
// The last name of a path, before its arguments.
fn leaf(path: Node<'_>) -> Option<&str> {
    path.children()
        .filter_map(|c| match c {
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => Some(slice(path, r)),
            _ => None,
        })
        .last()
        .filter(|_| path.kind() == N::Path)
}
fn direct_call<'a>(n: Node<'a>, path: &str) -> Option<Node<'a>> {
    (n.kind() == N::Postfix && first(n).is_some_and(|p| src(p) == path))
        .then(|| arg(n))
        .flatten()
}
fn start_of(n: Node<'_>) -> Span {
    n.range().start..n.range().start
}
