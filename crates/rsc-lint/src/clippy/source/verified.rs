//! Private comparisons on active, resolved source. The driver retains all project diagnostics.
//! Only compare complete items with direct, unshadowed names and the pinned default limits.
//! The caller verifies standard item identity, primitive operations, captures, effects and adjustments.
//! Skip an item when any of these facts is unknown. Suggestions cannot authorize a write.

mod bindings;
mod booleans;
mod definitions;
mod docs;
mod format;
mod loops;
mod numbers;
mod operators;
mod patterns;
mod signatures;
mod spans;
mod statements;
mod storage;
mod strings;

use super::{Change, Cow, Element, Kind, MACHINE, N, REVIEW, Range, SourceMatch, SyntaxNode, UNSPECIFIED};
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
    /// Scalar parameters, named constants and standard collections.
    Operators,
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
}

/// A primary diagnostic and all additional source locations in driver order.
#[derive(Debug)]
pub struct Report {
    /// The comparison and any supported proposals.
    pub finding: SourceMatch<'static>,
    /// Other source ranges, including additional primary spans and notes.
    pub locations: Vec<Span>,
    /// All offsets refer to the separately supplied documentation file.
    pub included: bool,
}

impl Report {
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
        self.0.push(Report {
            finding: SourceMatch::new(rule, span, message),
            locations: Vec::new(),
            included: false,
        });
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
        Group::Unknown => return Ok(Vec::new()),
        Group::Signatures => signatures::run(root, &mut out, enabled("clippy::must_use_without_reason")),
        Group::Bindings(limit) => bindings::run(root, limit, &mut out),
        Group::Operators => operators::run(root, &mut out),
        Group::Patterns => patterns::run(root, &mut out, enabled("clippy::manual_unwrap_or_default")),
        Group::Loops => loops::run(root, &mut out),
        Group::Format => format::run(root, &mut out),
        Group::Docs(include) => docs::run(root, &mut out, include),
        Group::Numbers => numbers::run(root, &mut out),
        Group::Booleans => booleans::run(root, &mut out),
        Group::Spans => spans::run(root, &mut out),
        Group::Statements => statements::run(root, &mut out),
        Group::Storage => storage::run(root, &mut out),
        Group::Definitions => definitions::run(root, &mut out),
        Group::Strings => strings::run(root, &mut out, enabled("clippy::string_add_assign")),
    }
    out.0.retain(|r| enabled(r.finding.rule));
    if !matches!(group, Group::Docs(_)) {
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
fn ident(n: Node<'_>) -> Option<Span> {
    n.children().find_map(|c| match c {
        Element::Token(Kind::Ident, r) => Some(r),
        _ => None,
    })
}
fn name(n: Node<'_>) -> Option<&str> {
    Some(slice(n, ident(n)?))
}
fn word(n: Node<'_>, w: &str) -> bool {
    n.children().any(|c| match c {
        Element::Token(_, r) => slice(n, r) == w,
        Element::Node(_) => false,
    })
}
fn items(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|c| c.kind() == N::Item)
}
fn params(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|c| c.kind() == N::Parameter)
}
fn ty<'a>(item: Node<'a>, key: &str) -> Option<&'a str> {
    let p = params(item).find(|p| first(*p).is_some_and(|v| src(v).trim_start_matches("mut ") == key))?;
    child(p, N::Type).map(src)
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
