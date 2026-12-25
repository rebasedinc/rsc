//! One crate as the driver checks it in one build: each group, [`SourceChecks`], [`AttributeChecks`] and
//! [`types::Limits`] on each module file, and rustc `unreachable_pub`, with the levels of the package, the crate and each
//! file.

use std::collections::{BTreeMap, BTreeSet};

use super::{minimum::Scopes, *};
use crate::{
    CheckError,
    catalog::clippy,
    clippy::{
        AttributeChecks, SourceChecks,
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

// The rules whose level another rule reads at its place.
const READ: [&str; 6] = [
    pairs::RETURN,
    must_use::REASON,
    matches::REDUNDANT,
    "clippy::manual_unwrap_or_default",
    "clippy::match_bool",
    "clippy::match_same_arms",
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
    let config = package.config;
    let patch = match config.msrv() {
        Some([1, _, patch]) => u32::try_from(patch).unwrap_or(0),
        _ => package.patch,
    };
    let version = (msrv(config, package.minor), patch);
    // A conditional attribute that the host cannot decide counts as inactive.
    let policies: Vec<_> = facts
        .files()
        .enumerate()
        .map(|(file, (_, tree))| SourcePolicy::read(tree, 1 << 24, |r| facts.active(file, &r) == Some(true)))
        .collect();
    let crate_policy = match policies.first() {
        Some(Ok(policy)) => policy,
        Some(Err(e)) => return vec![(0, Err(e.clone()))],
        None => return Vec::new(),
    };
    // A file inherits the levels at the `mod` items above it, as the driver applies `#[allow(..)] mod m;` to `m.rs`.
    let inherit = |file: usize, e: Entry<'static>| -> Option<Level> {
        let Decision::Level(mut inherited) = crate_policy.crate_level(e.name, e.groups, level(e)) else {
            return None;
        };
        let mut chain = Vec::new();
        let mut at = facts.declaration(file);
        while let Some(d) = at.filter(|_| chain.len() < 64) {
            chain.push(d);
            at = facts.declaration(d.0);
        }
        for (parent, offset) in chain.into_iter().rev() {
            match policies
                .get(parent)?
                .as_ref()
                .ok()?
                .at(offset, e.name, e.groups, inherited)?
            {
                Decision::Level(l) => inherited = l,
                Decision::Expect(_) => return None,
            }
        }
        Some(inherited)
    };
    // The level of a rule at an offset of a file, or none where the rule is off or expected.
    let on = |file: usize, e: Entry<'static>, at: usize| -> Option<Level> {
        let policy = policies.get(file)?.as_ref().ok()?;
        match policy.at(at, e.name, e.groups, inherit(file, e)?)? {
            Decision::Level(l) if l != Level::Allow => Some(l),
            _ => None,
        }
    };
    let read = |file| {
        READ.into_iter()
            .filter_map(clippy)
            .map(move |e| (e, inherit(file, e)))
            .collect()
    };
    let above: Vec<Vec<_>> = (0..policies.len()).map(read).collect();
    let types = rsc_analysis::Types::new(facts, code, store);
    let limits = types::Limits {
        avoid_breaking_exported_api: config
            .boolean("avoid-breaking-exported-api")
            .filter(|_| config.sets("avoid-breaking-exported-api"))
            .unwrap_or(true),
        complexity: setting(config, "type-complexity-threshold", 250),
        vec_box: setting(config, "vec-box-size-threshold", 4096),
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    // A file has the version of its `mod` item, which stands in an earlier file.
    let mut scopes: Vec<Scopes> = Vec::new();
    for (file, ((path, tree), policy)) in facts.files().zip(&policies).enumerate() {
        let around = facts
            .declaration(file)
            .and_then(|(parent, offset)| Some(scopes.get(parent)?.at(offset)));
        scopes.push(Scopes::read(tree.root(), around.unwrap_or(version)));
        // The selected branch of a `cfg_if!` is a second tree of its file. The file holds it as a macro call.
        if !seen.insert(path) {
            continue;
        }
        let policy = match policy {
            Ok(policy) => policy,
            Err(e) => {
                out.push((file, Err(e.clone())));
                continue;
            }
        };
        let root = tree.root();
        let scopes = &scopes[file];
        // A check that reads one version runs once for each version of the file. A finding counts in the run of the
        // version at its place.
        let minors = scopes.minors();
        let counts = |minor: u32, hit: &SourceMatch<'_>| scopes.at(hit.range.start).0 == minor;
        let levels = Levels {
            above: &above[file],
            policy,
        };
        let exports = Exports {
            levels: Some(levels),
            ..Exports::new(facts, file).with_types(&types)
        };
        // A rule can be on in part of the file when the file names it or one of its groups.
        let text = src(root);
        let named: BTreeSet<&str> = text
            .match_indices("clippy::")
            .filter_map(|(i, _)| {
                text.get(i..)?
                    .split(|c: char| !c.is_alphanumeric() && c != '_' && c != ':')
                    .next()
            })
            .collect();
        let enabled = |rule: &'static str| {
            clippy(rule).is_some_and(|e| {
                inherit(file, e).is_none_or(|l| l != Level::Allow) || e.selectors().any(|s| named.contains(s))
            })
        };
        // The driver lints after `cfg` removes code. An item without facts is removed.
        // A macro call, a `macro_rules!` and an extern block have no facts of their own.
        let dead: Vec<Span> = nodes(root, N::Item)
            .filter(|n| facts.item(file, *n).is_none() && !word(*n, "!") && !(word(*n, "extern") && word(*n, "{")))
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
            if off_in_tests(hit.rule, config) && (in_tests(root, r.start) || exports.above(in_tests)) {
                return;
            }
            let Some(e) = clippy(hit.rule) else { return };
            let off = |(f, at): (usize, usize)| on(f, e, at).is_none();
            if let Some(l) = on(file, e, site).filter(|_| !definition.is_some_and(off)) {
                out.push((file, Ok((l, hit))));
            }
        };
        // The files below the directory of the module, by their path in that directory.
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let dir = match name {
            "mod.rs" | "lib.rs" | "main.rs" => parent,
            _ => path.strip_suffix(".rs").unwrap_or(path),
        };
        let files: Vec<(&str, &str)> = facts
            .files()
            .filter_map(|(p, t)| {
                let p = if dir.is_empty() {
                    p
                } else {
                    p.strip_prefix(dir)?.strip_prefix('/')?
                };
                Some((p, str::from_utf8(t.source()).ok()?))
            })
            .collect::<BTreeMap<_, _>>()
            .into_iter()
            .collect();
        for mut group in [
            // `0` is a start value: a group that depends on the Rust version gets each version before its run.
            Group::Signatures,
            Group::Bindings(4),
            Group::Operators(0),
            Group::Patterns(0),
            Group::Loops,
            Group::Format {
                minor: 0,
                mixed: true,
                macros: package.macros,
            },
            Group::Docs(None),
            Group::Numbers,
            Group::Booleans(0),
            Group::Spans,
            Group::Statements,
            Group::Storage,
            Group::Definitions(0),
            Group::Strings,
            Group::Lifetimes,
            Group::Traits,
            Group::Members,
            Group::Branches,
            Group::Options,
            Group::Arithmetic(0),
            Group::Expressions,
            Group::Collections,
            Group::Iterators(0),
            Group::Methods(0),
            Group::Borrows,
            Group::Platform,
            Group::External,
            Group::Standard,
            Group::Imports {
                limit: 2,
                rename: ("", ""),
                crates: package.crates,
            },
            Group::Spelling {
                minimum: 1,
                nesting: 0,
                module: None,
                allowed: &["i", "j", "x", "y", "z", "w", "n"],
            },
            Group::Modules {
                files: &files,
                limit: 1_000_000,
                braces: &[],
                ordering: &["enum", "impl", "module", "struct", "trait"],
            },
            Group::Settings(25),
            Group::Futures {
                sizes: &[],
                limit: 16_384,
                held: &[],
            },
            Group::Layout {
                frames: &[],
                array: 16_384,
                stack: 512_000,
                by_value: 256,
                variant: 200,
            },
            Group::Flow(&[]),
            Group::Macros(&[]),
        ] {
            let runs = if group.minor().is_some() {
                &minors[..]
            } else {
                &minors[..1]
            };
            for &minor in runs {
                if let Some(m) = group.minor() {
                    *m = minor;
                }
                // The only error is invalid UTF-8, a syntax error that stopped the file above.
                for report in compare(root, group, enabled, Some(exports), config).unwrap_or_default() {
                    let hit = report.finding;
                    // An included report refers to other source.
                    if !report.included && (runs.len() == 1 || counts(minor, &hit)) {
                        let site = hit.range.end.saturating_sub(1).max(hit.range.start);
                        emit(site, report.since, report.definition, hit);
                    }
                }
            }
        }
        let mut versions = Output::default();
        versions::run(root, &mut versions, exports, scopes);
        for report in versions.0 {
            let hit = report.finding;
            emit(hit.range.start, 0, None, hit);
        }
        for &minor in &minors {
            let mut own = |mut hit: SourceMatch<'f>| {
                hit.proved |= hit.rule == SINGLE_COMPONENT_PATH_IMPORTS
                    && facts.files().nth(1).is_none()
                    && matches!(hit.change, Change::Remove(_))
                    && direct_imports(tree);
                if counts(minor, &hit) {
                    emit(hit.site, 0, None, hit);
                }
            };
            let mut checks = SourceChecks::default().minimum(minor).exports(exports);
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
                    let error = hit.rule == "clippy::result_unit_err" && exports.no_std() != Some(false);
                    emit(hit.site, if error { 81 } else { 0 }, None, hit);
                }
            }
        }
    }
    // This rule also reads the selected branch of a `cfg_if!`.
    for (file, report) in reachability::run(facts) {
        if let Some(level) = on(file, reachability::RULE, report.finding.range.start) {
            out.push((file, Ok((level, report.finding))));
        }
    }
    out
}
