//! One crate as the driver checks it in one build: the walk of the rows on each module file and rustc `unreachable_pub`,
//! with the levels of the package, the crate and each file.

use std::collections::BTreeSet;

use super::*;
use crate::{
    CheckError,
    catalog::{self, Entry, clippy},
    clippy::{Decision, RulePolicy, SourcePolicy},
};

/// The settings of the package around one crate. The host reads them, and the check reads no file.
#[derive(Clone, Copy, Debug)]
pub struct Package<'a> {
    /// The minor number of the minimum Rust 1.x version, or `u32::MAX` when the package states none.
    /// The `msrv` of `clippy.toml` wins, as in the driver.
    pub minor: u32,
    /// The patch number of the same version.
    pub patch: u32,
    /// The settings of the package's `clippy.toml`.
    pub config: &'a ClippyConfig,
    /// The external crates by the names that the code uses.
    pub crates: &'a [&'a str],
    /// The dependency macros that `#[clippy::format_args]` marks, as `log::info`. See [`format_macros`].
    pub macros: &'a [&'a str],
    /// The name of a crate that others can link. Its check also gives its record.
    pub library: Option<&'a str>,
    /// True when the compiler invocation uses `--test`. The flag `--cfg test` alone keeps the original entry point.
    pub harness: bool,
}

/// A finding with its effective level, or the error of a file.
pub type Found = Result<(Level, Finding), CheckError<'static>>;

// The rules of the passes before expansion. The driver runs them on each loaded file before `cfg` removes code
// (attrs::EarlyAttributes, nonstandard_macro_braces), so they also report inactive code.
const EARLY: [&str; 5] = [
    "clippy::non_minimal_cfg",
    "clippy::deprecated_cfg_attr",
    "clippy::deprecated_clippy_cfg_attr",
    "clippy::unnecessary_clippy_cfg",
    "clippy::nonstandard_macro_braces",
];

// Whether a rule is off in test code, by the settings of the package.
fn off_in_tests(rule: &str, config: &ClippyConfig) -> bool {
    let key = match rule {
        "clippy::assigning_clones"
        | "clippy::disallowed_names"
        | "clippy::explicit_write"
        | "clippy::missing_assert_message"
        | "clippy::unnecessary_debug_formatting" => return true,
        "clippy::incompatible_msrv" => return config.boolean("check-incompatible-msrv-in-tests") == Some(false),
        "clippy::dbg_macro" => "allow-dbg-in-tests",
        "clippy::expect_used" => "allow-expect-in-tests",
        "clippy::indexing_slicing" => "allow-indexing-slicing-in-tests",
        "clippy::panic" => "allow-panic-in-tests",
        "clippy::print_literal"
        | "clippy::print_stderr"
        | "clippy::print_stdout"
        | "clippy::print_with_newline"
        | "clippy::println_empty_string" => "allow-print-in-tests",
        "clippy::unwrap_used" => "allow-unwrap-in-tests",
        "clippy::useless_vec" => "allow-useless-vec-in-tests",
        _ => return false,
    };
    config.boolean(key) == Some(true)
}

// A test function can contain other items.
fn in_tests(n: Node<'_>) -> bool {
    matches!(n.kind(), N::File | N::Item | N::Statement | N::Block) && modules::test(n)
}

/// The levels of the rules at each place of a crate.
pub(super) struct Levels<'a> {
    policies: Vec<Result<SourcePolicy<'a>, CheckError<'static>>>,
    start: &'a dyn Fn(Entry<'static>) -> Level,
}

impl Levels<'_> {
    /// The level of a rule at an offset of a file. A file inherits the levels at the `mod` items above it, as the driver
    /// applies `#[allow(..)] mod m;` to `m.rs`. A rule that the source expects has no level.
    pub(super) fn at(
        &self,
        facts: &rsc_resolve::Crate<'_>,
        file: usize,
        e: Entry<'static>,
        at: usize,
    ) -> Option<Level> {
        let mut policy = RulePolicy::new(e.name, e.groups, (self.start)(e), Level::Warn);
        let mut places = Vec::new();
        let mut child = file;
        while let Some((parent, start)) = facts.declaration(child) {
            if EARLY.contains(&e.name) {
                policy = policy.declaration(self.policies.get(parent)?.as_ref().ok()?, parent, start);
                break;
            }
            // A chain of files is no longer than the crate.
            if places.len() >= self.policies.len() {
                return None;
            }
            places.push((parent, start));
            child = parent;
        }
        for (file, at) in places.into_iter().rev().chain([(file, at)]) {
            policy = policy.at(self.policies.get(file)?.as_ref().ok()?, file, at)?;
        }
        match policy.decision().1 {
            Decision::Level(level) => Some(level),
            Decision::Expect(_) => None,
        }
    }

    // The level of a rule after the attributes of the crate root.
    fn above(&self, e: Entry<'static>) -> Option<Level> {
        let root = self.policies.first()?.as_ref().ok()?;
        match root.crate_level(e.name, e.groups, (self.start)(e)) {
            Decision::Level(level) => Some(level),
            Decision::Expect(_) => None,
        }
    }
}

const ROWS: &[&[Row]] = &[
    amounts::ROWS,
    arithmetic::ROWS,
    super::attributes::ROWS,
    bindings::ROWS,
    booleans::ROWS,
    borrows::ROWS,
    branches::ROWS,
    casts::ROWS,
    collections::ROWS,
    comparisons::ROWS,
    definitions::ROWS,
    disallowed::ROWS,
    docs::ROWS,
    expressions::ROWS,
    external::ROWS,
    flow::ROWS,
    format::ROWS,
    futures::ROWS,
    gaps::ROWS,
    imports::ROWS,
    indexing::ROWS,
    iterators::ROWS,
    layout::ROWS,
    lengths::ROWS,
    lets::ROWS,
    lifetimes::ROWS,
    literals::ROWS,
    loops::ROWS,
    matches::ROWS,
    members::ROWS,
    methods::ROWS,
    modules::ROWS,
    must_use::ROWS,
    numbers::ROWS,
    operands::ROWS,
    operators::ROWS,
    options::ROWS,
    pairs::ROWS,
    patterns::ROWS,
    platform::ROWS,
    recursion::ROWS,
    references::ROWS,
    repetitions::ROWS,
    returns::ROWS,
    settings::ROWS,
    signatures::ROWS,
    spacing::ROWS,
    spans::ROWS,
    spelling::ROWS,
    standard::ROWS,
    statements::ROWS,
    storage::ROWS,
    strings::ROWS,
    stripping::ROWS,
    traits::ROWS,
    super::types::ROWS,
    units::ROWS,
    versions::ROWS,
];

/// The checks of each module that can report a rule that is on in a part of the crate.
struct Selected {
    files: Vec<OnFile>,
    nodes: Vec<Vec<OnNode>>,
    bodies: Vec<Vec<OnBody>>,
}

impl Selected {
    fn new(on: impl Fn(&str) -> bool) -> Option<Self> {
        let mut rows = ROWS.iter().copied().flatten().filter(|r| r.rules().any(&on)).peekable();
        rows.peek()?;
        let mut all = Self {
            files: Vec::new(),
            nodes: vec![Vec::new(); FORMS],
            bodies: vec![Vec::new(); FORMS],
        };
        for Row(_, check) in rows {
            match check {
                Check::File(run) => all.files.push(*run),
                Check::Node(forms, run) => forms.iter().for_each(|f| all.nodes[*f as usize].push(*run)),
                Check::Body(forms, run) => forms.iter().for_each(|f| all.bodies[*f as usize].push(*run)),
            }
        }
        Some(all)
    }
}

/// An item that the walk stands in, or an argument of a macro with a body of its own.
struct Open<'a> {
    owner: Node<'a>,
    // The place around the owner.
    around: Cx<'a>,
    // The positions of the body of a function or of the value of a constant, and that body with its types.
    inside: Range<u32>,
    body: OnceCell<Option<Body<'a>>>,
}

// Call each selected check for a file, one time for each node of its forms, in the order of the source.
fn walk<'a>(mut cx: Cx<'a>, selected: &Selected, out: &mut Output) -> Vec<Span> {
    let mut dead = Vec::new();
    let scopes = &cx.krate.files[cx.file].scopes;
    for &minor in &scopes.minors() {
        let start = out.0.len();
        cx.minor = minor;
        for run in &selected.files {
            run(&cx, out);
        }
        // A finding counts in the run of the version at its place.
        let found = out.0.split_off(start);
        out.0.extend(
            found
                .into_iter()
                .filter(|r| scopes.at(r.finding.range.start).0 == minor),
        );
    }
    let mut open: Vec<Open<'a>> = Vec::new();
    for n in cx.root.descendants() {
        let at = n.positions();
        while let Some(item) = open.pop_if(|i| i.owner.positions().end <= at.start) {
            cx = item.around;
        }
        let form = form(n);
        // A macro call, macro definition or extern block can lack facts even in active code.
        if n.kind() == N::Item
            && !matches!(form, Form::Item | Form::MacroRules | Form::ExternBlock)
            && cx.facts(n).is_none()
        {
            dead.push(n.range());
        }
        let (nodes, bodies) = (&selected.nodes[form as usize], &selected.bodies[form as usize]);
        if !nodes.is_empty() || !bodies.is_empty() {
            cx.minor = scopes.at(n.range().start).0;
        }
        for run in nodes {
            run(&cx, n, out);
        }
        if !bodies.is_empty()
            && let Some(item) = open.last()
            // Array lengths in a signature have types even though they precede the body.
            && (item.inside.contains(&at.start)
                || !item.inside.is_empty() && cx.between(item.owner, n).any(|p| p.kind() == N::Type && word(p, ";")))
            && let Some(body) = item.body.get_or_init(|| Body::of(&cx, item.owner))
        {
            let body = Body { cx, ..*body };
            for run in bodies {
                run(&body, n, out);
            }
        }
        let body = match form {
            Form::Fn => child(n, N::Block),
            Form::Const | Form::Static if word(n, "=") => n.child_nodes().last(),
            Form::Argument => cx
                .definition(cx.file, n.range().start)
                .filter(|own| own.range() == n.range()),
            _ => None,
        };
        if n.kind() == N::Item || body.is_some() {
            open.push(Open {
                owner: n,
                around: cx,
                inside: body.map_or(0..0, |b| b.positions()),
                body: OnceCell::new(),
            });
        }
        if n.kind() == N::Item {
            cx.item = Some(n);
            cx.top = cx.top.or(Some(n));
            if form == Form::Fn {
                cx.inner = Some(n);
                cx.outer = cx.outer.or(Some(n));
            }
        }
    }
    dead
}

/// Check each module file of a crate in one build, with its types. `level` gives the level of a rule before
/// source attributes: from the `[lints]` table of Cargo, the command line or the default of the pinned driver.
/// Apply the attributes of the crate root, of each `mod` item above a file and of the file. Drop each finding in code
/// that the host `cfg` removes, such as a `#[test]` function without `test`. Each result holds the index of its file in
/// `facts`.
/// `code` is the same crate with the output of its macros, and `store` holds the records of the other crates.
/// A file with a syntax error or an unreadable policy gives its error and no finding. Syntax that only needs a nightly
/// feature is no error: the compiler checks the feature, as for the driver.
/// The result covers the files whose path `asked` selects. Each other file can be its outline
/// ([`rsc_analysis::outline`]).
/// The second result is the record of a library, as [`rsc_analysis::typed::record`] gives it.
pub fn check_crate(
    facts: &rsc_resolve::Crate<'_>,
    code: &rsc_analysis::Source<'_>,
    store: rsc_analysis::store::Store,
    package: &Package<'_>,
    asked: impl Fn(&str) -> bool,
    level: impl Fn(Entry<'static>) -> Level,
) -> (Vec<(usize, Found)>, Option<rsc_analysis::store::Record>) {
    // Only a library record or a selected Clippy check needs inference.
    let types = std::cell::LazyCell::new(|| rsc_analysis::Types::new(facts, code, store));
    // A type with too many levels leaves the library without a record.
    let record = package.library.and_then(|name| types.record(name).ok());
    // A conditional attribute that the host cannot decide counts as inactive.
    let policies: Vec<_> = facts
        .files()
        .enumerate()
        .map(|(file, (_, tree))| SourcePolicy::read(tree, 1 << 24, |r| facts.active(file, &r) == Some(true)))
        .collect();
    match policies.first() {
        Some(Ok(_)) => {}
        Some(Err(e)) => return (vec![(0, Err(e.clone()))], record),
        None => return (Vec::new(), record),
    }
    let levels = Levels {
        policies,
        start: &level,
    };
    // A rule can be on in a part of the crate when a file names it or one of its groups.
    let named: BTreeSet<&str> = facts
        .files()
        .flat_map(|(_, tree)| {
            let text = src(tree.root());
            text.match_indices("clippy::").filter_map(move |(i, _)| {
                text.get(i..)?
                    .split(|c: char| !c.is_alphanumeric() && c != '_' && c != ':')
                    .next()
            })
        })
        .collect();
    let selected = Selected::new(|rule| {
        let e = catalog::rule(rule).expect("each row names rules of the catalog");
        levels.above(e) != Some(Level::Allow)
            || levels.policies.len() > 1 && EARLY.contains(&e.name) && level(e) != Level::Allow
            || e.selectors().any(|s| named.contains(s))
    });
    let documents: Vec<_> = docs::ROWS.iter().chain(gaps::ROWS).flat_map(Row::rules).collect();
    // A disabled check still reports a policy error and returns the library record.
    let checks = selected.map(|rules| (rules, Krate::new(facts, &types, package, &levels)));
    let config = package.config;
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (file, (path, tree)) in facts.files().enumerate() {
        // The selected branch of a `cfg_if!` is a second tree of its file. The file holds it as a macro call.
        if !seen.insert(path) || !asked(path) {
            continue;
        }
        if let Err(error) = &levels.policies[file] {
            out.push((file, Err(error.clone())));
            continue;
        }
        let Some((selected, krate)) = &checks else { continue };
        let root = tree.root();
        let scopes = &krate.files[file].scopes;
        let cx = Cx {
            krate,
            config,
            file,
            root,
            minor: u32::MAX,
            item: None,
            top: None,
            inner: None,
            outer: None,
        };
        let mut found = Output::default();
        let dead = walk(cx, selected, &mut found);
        for mut report in found.0 {
            let (rule, span) = (report.finding.rule, report.finding.range.clone());
            let minor = scopes.at(span.start).0;
            if minor < report.since || !minimum::met(rule, minor, &cx, span.start) || nested(&cx, &report) {
                continue;
            }
            let removed = facts.active(file, &span) == Some(false)
                || dead.iter().any(|d| d.start <= span.start && span.end <= d.end);
            if removed && !EARLY.contains(&rule)
                || off_in_tests(rule, config) && (cx.within(span.start, in_tests) || cx.above(in_tests))
            {
                continue;
            }
            let Some(e) = clippy(rule) else { continue };
            let on = |file, at| levels.at(facts, file, e, at).filter(|l| *l != Level::Allow);
            let level = on(file, report.level_at);
            let defined = report.definition.is_none_or(|(file, at)| on(file, at).is_some());
            let Some(level) = level.filter(|_| defined) else {
                continue;
            };
            // The text of a rule on documentation is itself a comment.
            if !rule.strip_prefix("clippy::").is_some_and(|r| documents.contains(&r)) {
                keep_comments(&cx, &mut report);
            }
            whole_lines(root, &mut report);
            out.push((file, Ok((level, report.finding))));
        }
    }
    let asked: Vec<_> = facts.files().map(|(path, _)| asked(path)).collect();
    // This rule also reads the selected branch of a `cfg_if!`.
    for (file, report) in reachability::run(facts).into_iter().filter(|(file, _)| asked[*file]) {
        let level = levels.at(facts, file, reachability::RULE, report.finding.range.start);
        if let Some(level) = level.filter(|l| *l != Level::Allow) {
            out.push((file, Ok((level, report.finding))));
        }
    }
    (out, record)
}

// As rustc prints a suggestion: a removal from the start of a line to its end also removes the line end.
fn whole_lines(root: Node<'_>, report: &mut Report) {
    for (span, _, text) in &mut report.finding.edits {
        let before = slice(root, 0..span.start);
        let whole = text.is_empty() && (before.is_empty() || before.ends_with('\n'));
        let after = slice(root, span.end..root.range().end);
        let ending = ["\r\n", "\n"].into_iter().find(|e| whole && after.starts_with(e));
        span.end += ending.map_or(0, str::len);
    }
}

// Drop an edit that removes a comment. An edit can move one.
fn keep_comments(cx: &Cx<'_>, report: &mut Report) {
    let root = cx.root;
    let comment = |k| matches!(k, Kind::LineComment(_) | Kind::BlockComment(_));
    let comments = |r: &Span| {
        let r = r.clone();
        let around = cx.holding(&r).unwrap_or(root);
        around
            .tokens()
            .filter(|(k, _)| comment(*k))
            .map(|(_, c)| c)
            .filter(move |c| r.start < c.end && c.start < r.end)
    };
    let edits = &report.finding.edits;
    // Count each occurrence once. Identical text inside a string is not a comment.
    let parts = if report.alternatives { 1 } else { edits.len().max(1) };
    let lost = edits.chunks(parts).any(|choice| {
        let mut needed = BTreeMap::<_, usize>::new();
        for range in choice.iter().flat_map(|(r, ..)| comments(r)) {
            *needed.entry(&root.source()[range]).or_default() += 1;
        }
        if needed.is_empty() {
            return false;
        }
        for (_, _, text) in choice {
            let bytes = text.as_bytes();
            for token in rsc_syntax::lex(bytes, root.edition()).filter(|t| comment(t.kind)) {
                if let Some(count) = needed.get_mut(&bytes[token.range]) {
                    *count = count.saturating_sub(1);
                }
            }
        }
        needed.values().any(|&count| count > 0)
    });
    if lost {
        report.finding.edits.clear();
        report.finding.correction = None;
        report.finding.proved = false;
    }
}
