//! Private comparisons on active, resolved source. The driver retains all project diagnostics.
//! Only compare complete items with direct, unshadowed names and the selected package limits.
//! The caller verifies standard item identity, primitive operations, captures, effects and adjustments.
//! Skip an item when any of these facts is unknown. Suggestions cannot authorize a write.

mod arithmetic;
mod bindings;
mod booleans;
mod borrows;
mod branches;
mod collections;
mod definitions;
mod docs;
mod expressions;
mod external;
mod flow;
mod format;
mod futures;
mod imports;
mod iterators;
mod layout;
mod lifetimes;
mod loops;
mod macros;
mod members;
mod modules;
mod numbers;
mod operators;
mod options;
mod patterns;
mod platform;
mod reachability;
mod settings;
mod signatures;
mod spans;
mod spelling;
mod standard;
mod statements;
mod storage;
mod strings;
mod traits;

use super::{
    Change, Cow, Element, Kind, MACHINE, N, PLACEHOLDERS, REVIEW, Range, SourceMatch, SyntaxNode, UNSPECIFIED,
};
use crate::clippy::binary;
use rsc_analysis::method_name;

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
    /// Closed local enums, irrefutable bindings and standard guards.
    Patterns,
    /// Standard iterators, slices and simple local control flow.
    Loops,
    /// Standard formatting macros with direct display arguments.
    Format,
    /// Line documentation. Supply the resolved include path and text when available.
    Docs(Option<(&'a str, &'a str)>),
    /// Unsigned shifts, signed remainders and direct floating constants.
    Numbers,
    /// Pure conditions, default integer results and eager values.
    Booleans,
    /// Direct parameter types, immutable borrows and standard pointers.
    Spans,
    /// Flat scopes with local calls and ordinary return positions.
    Statements,
    /// Standard allocations, local values without destructors and no escaping borrows.
    Storage,
    /// Direct local definitions with ordinary visibility and default field values.
    Definitions,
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
    /// Primitive bounds, floating evaluation, saturating operations, nonzero values and inferred type.
    Arithmetic,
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
    /// Verified configuration, minimum Rust version, allow lists, reachable declarations and limits.
    Settings {
        /// Forbidden canonical item paths.
        disallowed: &'a [&'a str],
        /// Minimum Rust 1.x minor version.
        minor: u32,
        /// Maximum accepted cognitive complexity.
        complexity: usize,
    },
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
    Iterators,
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
    /// Verify the minimum library version, all static uses and initialization semantics.
    Standard,
    /// External macros in resolution order for one module import. Include implicit references.
    Macros(&'a [&'a str]),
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
}

impl Report {
    fn new(rule: &'static str, message: impl Into<Cow<'static, str>>, span: Span) -> Self {
        Self {
            finding: SourceMatch::new(rule, span, message),
            locations: Vec::new(),
            included: false,
        }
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
}

#[derive(Default)]
struct Output(Vec<Report>);

impl Output {
    fn add(&mut self, rule: &'static str, message: impl Into<Cow<'static, str>>, span: Span) -> &mut Report {
        self.0.push(Report::new(rule, message, span));
        self.0.last_mut().expect("just inserted a diagnostic")
    }
}

/// Compare one resolved group. The caller supplies uniform effective levels for this input.
/// Resolve policy before choosing between competing diagnostics.
///
/// # Errors
/// Return the source range for invalid UTF-8.
pub fn check(
    root: SyntaxNode<'_>,
    group: Group<'_>,
    enabled: impl Fn(&'static str) -> bool,
) -> Result<Vec<Report>, Range<usize>> {
    str::from_utf8(root.source()).map_err(|_| 0..root.source().len())?;
    let mut out = Output::default();
    match group {
        Group::Imports { limit, rename, crates } => imports::run(root, &mut out, limit, rename, crates),
        Group::Spelling {
            minimum,
            nesting,
            module,
            allowed,
        } => spelling::run(root, &mut out, [minimum, nesting], module, allowed, &enabled),
        Group::Lifetimes => lifetimes::run(root, &mut out),
        Group::Traits => traits::run(root, &mut out),
        Group::Members => members::run(root, &mut out),
        Group::Branches => branches::run(root, &mut out),
        Group::Options => options::run(root, &mut out, &enabled),
        Group::Arithmetic => arithmetic::run(root, &mut out),
        Group::Expressions => expressions::run(root, &mut out),
        Group::Collections => collections::run(root, &mut out),
        Group::Modules {
            files,
            limit,
            braces,
            ordering,
        } => modules::run(root, &mut out, files, limit, braces, ordering),
        Group::Settings {
            disallowed,
            minor,
            complexity,
        } => settings::run(root, &mut out, disallowed, minor, complexity),
        Group::Futures { sizes, limit, held } => futures::run(root, &mut out, sizes, limit, held),
        Group::Iterators => iterators::run(root, &mut out),
        Group::Layout {
            frames,
            array,
            stack,
            by_value,
            variant,
        } => layout::run(root, &mut out, frames, [array, stack, by_value, variant]),
        Group::Flow(origins) => flow::run(root, &mut out, origins, enabled("clippy::single_call_fn")),
        Group::Borrows => borrows::run(root, &mut out, enabled("clippy::ref_patterns")),
        Group::Platform => platform::run(root, &mut out),
        Group::External => external::run(root, &mut out),
        Group::Standard => standard::run(root, &mut out),
        Group::Macros(names) => macros::run(root, &mut out, names),
        Group::Unknown => return Ok(Vec::new()),
        Group::Signatures => signatures::run(root, &mut out, enabled("clippy::must_use_without_reason")),
        Group::Bindings(limit) => bindings::run(root, limit, &mut out),
        Group::Operators(minor) => operators::run(root, &mut out, minor),
        Group::Patterns => patterns::run(root, &mut out, enabled("clippy::manual_unwrap_or_default")),
        Group::Loops => loops::run(root, &mut out),
        Group::Format => format::run(root, &mut out),
        Group::Docs(include) => docs::run(root, &mut out, include),
        Group::Numbers => numbers::run(root, &mut out),
        Group::Booleans => booleans::run(root, &mut out, &enabled),
        Group::Spans => spans::run(root, &mut out),
        Group::Statements => statements::run(root, &mut out),
        Group::Storage => storage::run(root, &mut out),
        Group::Definitions => definitions::run(root, &mut out),
        Group::Strings => strings::run(root, &mut out, enabled("clippy::string_add_assign")),
    }
    out.0.retain(|r| enabled(r.finding.rule));
    if !matches!(group, Group::Docs(_)) && out.0.iter().any(|r| !matches!(r.finding.change, Change::None)) {
        let comments: Vec<_> = root
            .tokens()
            .filter_map(|(k, r)| matches!(k, Kind::LineComment(_) | Kind::BlockComment(_)).then_some(r))
            .collect();
        for report in &mut out.0 {
            let hit = &mut report.finding;
            let overlaps = |r: &Span| {
                let i = comments.partition_point(|c| c.end <= r.start);
                comments.get(i).is_some_and(|c| c.start < r.end)
            };
            if overlaps(&hit.range)
                || match &hit.change {
                    Change::Suggest(r, ..) => overlaps(r),
                    Change::Multipart(_, parts) => parts.iter().any(|(r, _)| overlaps(r)),
                    _ => false,
                }
            {
                hit.change = Change::None;
            }
        }
    }
    Ok(out.0)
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
fn bare(n: Node<'_>) -> Node<'_> {
    if n.kind() == N::Aggregate && src(n).starts_with('(') {
        one(n).unwrap_or(n)
    } else {
        n
    }
}
fn op<'a>(n: Node<'a>, symbol: &str) -> Option<(Node<'a>, Node<'a>)> {
    let [a, o, b] = binary(bare(n))?;
    (src(o) == symbol).then_some((a, b))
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
// A restricted form such as `pub(crate)` never exports the item.
fn exported(n: Node<'_>) -> Option<Node<'_>> {
    child(n, N::Visibility).filter(|v| src(*v) == "pub")
}
// The ranges whose `pub` items the crate does not export: each inline module without `pub` that no `pub use` of
// this file names, and the inherent implementations of each type that is not exported.
// A re-export from another file needs the module facts of the host.
fn hidden(root: Node<'_>) -> Vec<Span> {
    let item = |n: &Node<'_>, kinds: &[&str]| n.kind() == N::Item && kinds.iter().any(|k| word(*n, k));
    let uses: Vec<_> = root
        .descendants()
        .filter(|n| item(n, &["use"]) && exported(*n).is_some())
        .collect();
    let mut ranges: Vec<_> = root
        .descendants()
        .filter(|n| item(n, &["mod"]) && exported(*n).is_none())
        .filter(|n| !name(*n).is_some_and(|key| uses.iter().any(|u| occurrences(*u, key).next().is_some())))
        .map(|n| n.range())
        .collect();
    let private: Vec<_> = root
        .descendants()
        .filter(|n| item(n, &["struct", "enum"]) && open(*n, &ranges).is_none())
        .filter_map(name)
        .collect();
    let owned = root
        .descendants()
        .filter(|n| item(n, &["impl"]) && !word(*n, "for"))
        .filter(|n| {
            child(*n, N::Type).is_some_and(|t| {
                let path = src(t).split('<').next().unwrap_or_default();
                private.contains(&path.rsplit("::").next().unwrap_or(path).trim())
            })
        })
        .map(|n| n.range());
    ranges.extend(owned);
    ranges
}
// An item inside a hidden range is not exported.
fn open<'a>(n: Node<'a>, hidden: &[Span]) -> Option<Node<'a>> {
    exported(n).filter(|_| {
        !hidden
            .iter()
            .any(|r| r.start < n.range().start && n.range().end <= r.end)
    })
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
fn ty<'a>(item: Node<'a>, key: &str) -> Option<&'a str> {
    let p = params(item).find(|p| first(*p).is_some_and(|v| src(v).trim_start_matches("mut ") == key))?;
    child(p, N::Type).map(src)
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
    matches!(t, "usize" | "isize") || super::casts::integer(t).is_some()
}
fn standalone(f: Node<'_>, n: Node<'_>) -> bool {
    child(f, N::Block).is_some_and(|body| body.child_nodes().filter_map(one).any(|v| v.range() == n.range()))
}
fn branches(n: Node<'_>) -> Option<(Node<'_>, Node<'_>, Option<Node<'_>>)> {
    if n.kind() != N::Expression || !word(n, "if") {
        return None;
    }
    let mut it = n.child_nodes();
    Some((one(it.next()?)?, it.next()?, it.next()))
}
fn integer(n: Node<'_>) -> Option<u64> {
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
// A closure or an async block. Its exits stay inside it.
fn closure(n: Node<'_>) -> bool {
    n.kind() == N::Expression
        && n.tokens()
            .next()
            .is_some_and(|(_, r)| matches!(slice(n, r), "|" | "move" | "async"))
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
fn direct_call<'a>(n: Node<'a>, path: &str) -> Option<Node<'a>> {
    (n.kind() == N::Postfix && first(n).is_some_and(|p| src(p) == path))
        .then(|| arg(n))
        .flatten()
}
fn start_of(n: Node<'_>) -> Span {
    n.range().start..n.range().start
}
