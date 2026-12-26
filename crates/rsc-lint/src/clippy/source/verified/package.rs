//! One crate as the driver checks it in one build: the walk of the rows, [`SourceChecks`], [`AttributeChecks`] and
//! [`types::Limits`] on each module file, and rustc `unreachable_pub`, with the levels of the package, the crate and each
//! file.

use std::collections::BTreeSet;

use super::*;
use crate::{
    CheckError,
    catalog::{self, Entry, clippy},
    clippy::{
        AttributeChecks, Decision, SourceChecks, SourcePolicy,
        source::{SINGLE_COMPONENT_PATH_IMPORTS, direct_imports},
        types,
    },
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
}

/// A finding with its effective level, or the error of a file.
pub type Found<'f> = Result<(Level, SourceMatch<'f>), CheckError<'static>>;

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

// Whether `#[cfg(test)]` stands on the file or on an item or a statement that holds the offset.
fn in_tests(root: Node<'_>, at: usize) -> bool {
    let test = |n: Node<'_>| {
        n.child_nodes().any(|a| {
            let text: String = src(a).split_whitespace().collect();
            a.kind() == N::Attribute && matches!(&*text, "#[cfg(test)]" | "#![cfg(test)]")
        })
    };
    root.descendants()
        .any(|n| matches!(n.kind(), N::File | N::Item | N::Statement | N::Block) && n.range().contains(&at) && test(n))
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
        let mut places = vec![(file, at)];
        while let Some(above) = places.last().and_then(|p| facts.declaration(p.0)) {
            // A chain of files is no longer than the crate.
            if places.len() > self.policies.len() {
                return None;
            }
            places.push(above);
        }
        let mut level = self.above(e)?;
        for (file, at) in places.into_iter().rev() {
            let policy = self.policies.get(file)?.as_ref().ok()?;
            let Decision::Level(own) = policy.at(at, e.name, e.groups, level)? else {
                return None;
            };
            level = own;
        }
        Some(level)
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
    bindings::ROWS,
    booleans::ROWS,
    borrows::ROWS,
    branches::ROWS,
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
    platform::ROWS,
    recursion::ROWS,
    references::ROWS,
    repetitions::ROWS,
    returns::ROWS,
    settings::ROWS,
    signatures::ROWS,
    spans::ROWS,
    spelling::ROWS,
    standard::ROWS,
    statements::ROWS,
    storage::ROWS,
    strings::ROWS,
    stripping::ROWS,
    traits::ROWS,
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
    fn new(on: impl Fn(&str) -> bool) -> Self {
        let mut all = Self {
            files: Vec::new(),
            nodes: vec![Vec::new(); FORMS],
            bodies: vec![Vec::new(); FORMS],
        };
        for Row(_, check) in ROWS
            .iter()
            .copied()
            .flatten()
            .filter(|r| r.0.is_empty() || r.rules().any(&on))
        {
            match check {
                Check::File(run) => all.files.push(*run),
                Check::Node(forms, run) => forms.iter().for_each(|f| all.nodes[*f as usize].push(*run)),
                Check::Body(forms, run) => forms.iter().for_each(|f| all.bodies[*f as usize].push(*run)),
            }
        }
        all
    }
}

/// An item that the walk stands in.
struct Open<'a> {
    // The position behind the item, and the place around it.
    end: u32,
    around: Cx<'a>,
    // The positions of the body of a function or of the value of a constant, and that body with its types.
    inside: Range<u32>,
    body: OnceCell<Option<Body<'a>>>,
}

// Call each selected check for a file, one time for each node of its forms, in the order of the source.
fn walk<'a>(mut cx: Cx<'a>, selected: &Selected, out: &mut Output) {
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
        while let Some(item) = open.pop_if(|i| i.end <= at.start) {
            cx = item.around;
        }
        let form = form(n);
        let (nodes, bodies) = (&selected.nodes[form as usize], &selected.bodies[form as usize]);
        if !nodes.is_empty() || !bodies.is_empty() {
            cx.minor = scopes.at(n.range().start).0;
        }
        for run in nodes {
            run(&cx, n, out);
        }
        if !bodies.is_empty()
            && let Some(item) = open.last().filter(|i| i.inside.contains(&at.start))
            && let Some(body) = item.body.get_or_init(|| Body::of(&cx, cx.item?))
        {
            let body = Body { cx, ..*body };
            for run in bodies {
                run(&body, n, out);
            }
        }
        if n.kind() == N::Item {
            let body = match form {
                Form::Fn => child(n, N::Block),
                Form::Const | Form::Static if word(n, "=") => n.child_nodes().last(),
                _ => None,
            };
            open.push(Open {
                end: at.end,
                around: cx,
                inside: body.map_or(0..0, |b| b.positions()),
                body: OnceCell::new(),
            });
            cx.item = Some(n);
            cx.top = cx.top.or(Some(n));
            if form == Form::Fn {
                cx.inner = Some(n);
                cx.outer = cx.outer.or(Some(n));
            }
        }
    }
}

/// Check each module file of a crate in one build, with its types. `level` gives the level of a rule before
/// source attributes: from the `[lints]` table of Cargo, the command line or the default of the pinned driver.
/// Apply the attributes of the crate root, of each `mod` item above a file and of the file. Drop each finding in code
/// that the host `cfg` removes, such as a `#[test]` function without `test`. Each result holds the index of its file in
/// `facts`.
/// `code` is the same crate with the output of its macros, and `store` holds the records of the other crates.
/// A file with a syntax error or an unreadable policy gives its error and no finding. Syntax that only needs a nightly
/// feature is no error: the compiler checks the feature, as for the driver.
pub fn check_crate<'f>(
    facts: &'f rsc_resolve::Crate<'_>,
    code: &rsc_analysis::Source<'_>,
    store: rsc_analysis::store::Store,
    package: &Package<'_>,
    level: impl Fn(Entry<'static>) -> Level,
) -> Vec<(usize, Found<'f>)> {
    // A conditional attribute that the host cannot decide counts as inactive.
    let policies: Vec<_> = facts
        .files()
        .enumerate()
        .map(|(file, (_, tree))| SourcePolicy::read(tree, 1 << 24, |r| facts.active(file, &r) == Some(true)))
        .collect();
    match policies.first() {
        Some(Ok(_)) => {}
        Some(Err(e)) => return vec![(0, Err(e.clone()))],
        None => return Vec::new(),
    }
    let errors: Vec<_> = policies.iter().map(|p| p.as_ref().err().cloned()).collect();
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
        levels.above(e) != Some(Level::Allow) || e.selectors().any(|s| named.contains(s))
    });
    let documents: Vec<_> = docs::ROWS.iter().chain(gaps::ROWS).flat_map(Row::rules).collect();
    let types = rsc_analysis::Types::new(facts, code, store);
    let krate = Krate::new(facts, &types, package, levels);
    let config = package.config;
    let limits = types::Limits {
        avoid_breaking_exported_api: config.boolean("avoid-breaking-exported-api") != Some(false),
        complexity: config.integer("type-complexity-threshold").unwrap_or(u64::MAX),
        vec_box: config.integer("vec-box-size-threshold").unwrap_or(u64::MAX),
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (file, (path, tree)) in facts.files().enumerate() {
        // The selected branch of a `cfg_if!` is a second tree of its file. The file holds it as a macro call.
        if !seen.insert(path) {
            continue;
        }
        if let Some(error) = &errors[file] {
            out.push((file, Err(error.clone())));
            continue;
        }
        let root = tree.root();
        let scopes = &krate.files[file].scopes;
        let cx = Cx {
            krate: &krate,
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
        walk(cx, &selected, &mut found);
        let found = found.0;
        // The driver lints after `cfg` removes code. An item without facts is removed.
        // A macro call, a `macro_rules!` and an extern block have no facts of their own.
        let dead: Vec<Span> = nodes(root, N::Item)
            .filter(|n| facts.item(file, *n).is_none())
            .filter(|n| !matches!(form(*n), Form::Item | Form::MacroRules | Form::ExternBlock))
            .map(|n| n.range())
            .collect();
        let mut emit = |site: usize, since: u32, definition: Option<(usize, usize)>, hit: SourceMatch<'f>| {
            let r = &hit.range;
            let minor = scopes.at(r.start).0;
            if minor < since || !minimum::met(hit.rule, minor, root, r.start) {
                return;
            }
            let removed =
                facts.active(file, r) == Some(false) || dead.iter().any(|d| d.start <= r.start && r.end <= d.end);
            if removed && !EARLY.contains(&hit.rule) {
                return;
            }
            if off_in_tests(hit.rule, config) && (in_tests(root, r.start) || cx.above(in_tests)) {
                return;
            }
            let Some(e) = clippy(hit.rule) else { return };
            let on = |file, at| krate.levels.at(facts, file, e, at).filter(|l| *l != Level::Allow);
            if let Some(l) = on(file, site).filter(|_| definition.is_none_or(|(f, at)| on(f, at).is_some())) {
                out.push((file, Ok((l, hit))));
            }
        };
        for mut report in found {
            if nested(root, &report) {
                continue;
            }
            // The text of a rule on documentation is itself a comment.
            let rule = report.finding.rule.strip_prefix("clippy::");
            if !rule.is_some_and(|r| documents.contains(&r)) {
                keep_comments(root, &mut report.finding);
            }
            let hit = report.finding;
            let site = hit.range.end.saturating_sub(1).max(hit.range.start);
            emit(site, report.since, report.definition, hit);
        }
        for &minor in &scopes.minors() {
            let mut own = |mut hit: SourceMatch<'f>| {
                hit.proved |= hit.rule == SINGLE_COMPONENT_PATH_IMPORTS
                    && facts.files().nth(1).is_none()
                    && matches!(hit.change, Change::Remove(_))
                    && direct_imports(tree);
                if scopes.at(hit.range.start).0 == minor {
                    emit(hit.site, 0, None, hit);
                }
            };
            let mut checks = SourceChecks::default().minimum(minor).exports(cx.public_module());
            for node in root.descendants() {
                checks.visit(node, |_, _| true, &mut own);
            }
            let rust = (1, u16::try_from(minor).unwrap_or(u16::MAX));
            // The policy read above succeeded on the same tree, so this check has no other error.
            if let Ok((_, found)) = AttributeChecks::new(|_| true).check(tree, usize::MAX, rust, |_| true) {
                found.into_iter().for_each(&mut own);
            }
        }
        // Each field type, and each signature outside a trait impl.
        let exported = |n: Node<'_>| {
            facts
                .item(file, n)
                .and_then(|i| i.effective)
                .is_some_and(|e| e.reachable == rsc_resolve::Visibility::Public)
        };
        let impls: Vec<Span> = nodes(root, N::Item)
            .filter(|n| word(*n, "impl") && word(*n, "for"))
            .map(|n| n.range())
            .collect();
        for node in root.descendants() {
            if node.kind() == N::Field
                && let Some(ty) = child(node, N::Type)
                && let Ok(Some(hit)) = limits.check(ty, exported(node), None)
            {
                emit(hit.site, 0, None, hit);
            }
            if function(node)
                && child(node, N::Block).is_some()
                && !impls
                    .iter()
                    .any(|r| r.start < node.range().start && node.range().end <= r.end)
                && let Ok(found) = limits.signature(node, exported(node))
            {
                for hit in found {
                    // `core` has the trait `Error` from this version.
                    let error = hit.rule == "clippy::result_unit_err" && krate.no_std != Some(false);
                    emit(hit.site, if error { 81 } else { 0 }, None, hit);
                }
            }
        }
    }
    // This rule also reads the selected branch of a `cfg_if!`.
    for (file, report) in reachability::run(facts) {
        let level = krate
            .levels
            .at(facts, file, reachability::RULE, report.finding.range.start);
        if let Some(level) = level.filter(|l| *l != Level::Allow) {
            out.push((file, Ok((level, report.finding))));
        }
    }
    out
}

// Drop an edit that removes a comment. An edit can move one.
fn keep_comments(root: Node<'_>, hit: &mut SourceMatch<'_>) {
    let comments = |r: &Span| {
        let r = r.clone();
        let holds = |c: &Node<'_>| c.range().start <= r.start && r.end <= c.range().end;
        let around = std::iter::successors(Some(root), |n| n.child_nodes().find(holds)).last();
        let around = around.unwrap_or(root);
        around
            .tokens()
            .filter(|(k, _)| matches!(k, Kind::LineComment(_) | Kind::BlockComment(_)))
            .map(|(_, c)| c)
            .filter(move |c| r.start < c.end && c.start < r.end)
    };
    let lost =
        |r: &Span, texts: &[&str]| comments(r).any(|c| !texts.iter().any(|t| t.contains(slice(root, c.clone()))));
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
        (hit.change, hit.proved) = (Change::None, false);
    }
}
