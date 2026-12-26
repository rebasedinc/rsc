//! Literal Clippy comparisons through the candidate predicates.

use rsc_lint::{
    Level::{Allow, Deny, Warn},
    clippy::{NumericOptions, feature_names},
};

const IDENTITY_OP: &str = "clippy::identity_op";

/// A prefix and suffix produce separate findings. Dropping one hides a second policy violation.
/// Keep the complete name for navigation and the original UTF-8 bytes in each suggestion.
#[test]
fn feature_affixes() {
    let rows = feature_names("no_é-support", Deny, Warn)
        .map(|m| (m.rule, m.level, m.suggested, m.to_string(), m.help()))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (
                "clippy::negative_feature_names",
                Deny,
                "é-support",
                r#"the "no_" prefix in the feature name "no_é-support" is negative"#.into(),
                r#"consider renaming the feature to "é-support", but make sure the feature adds functionality"#.into()
            ),
            (
                "clippy::redundant_feature_names",
                Warn,
                "no_é",
                r#"the "-support" suffix in the feature name "no_é-support" is redundant"#.into(),
                r#"consider renaming the feature to "no_é""#.into()
            ),
        ]
    );
    let same = feature_names("with-serde-support", Allow, Deny)
        .map(|m| m.suggested)
        .collect::<Vec<_>>();
    assert_eq!(same, ["serde-support", "with-serde"]);
}

/// A disabled prefix cannot suppress a suffix. A name made of an affix alone has no replacement.
#[test]
fn feature_policy() {
    for name in ["no-x", "no_x", "not-x", "not_x"] {
        assert_eq!(
            feature_names(name, Warn, Allow)
                .map(|m| m.suggested)
                .collect::<Vec<_>>(),
            ["x"]
        );
    }
    for name in ["use-x", "use_x", "with-x", "with_x", "x_support", "x-support"] {
        assert_eq!(
            feature_names(name, Allow, Warn)
                .map(|m| m.suggested)
                .collect::<Vec<_>>(),
            ["x"]
        );
    }
    for name in [
        "no-",
        "not_",
        "_support",
        "without-std",
        "No-std",
        "nostd",
        "feature-no-std",
        "use",
    ] {
        assert_eq!(feature_names(name, Warn, Warn).next(), None, "{name}");
    }
    assert_eq!(feature_names("no-std", Allow, Deny).next(), None);
    assert_eq!(
        feature_names("no-std_support", Warn, Allow).next().unwrap().suggested,
        "std_support"
    );
    assert_eq!(
        feature_names("no-std_support", Allow, Warn).next().unwrap().suggested,
        "no-std"
    );
}

/// A scope must end at its owner. The latest rule or group on that owner wins.
/// An expectation must keep its original span after a UTF-8 edit and undo.
#[test]
fn scoped_policy() {
    use rsc_lint::clippy::{Decision, SourcePolicy};
    use rsc_syntax::{Edition, ParseRevision};
    let src = r#"#![deny(warnings)]
#[allow(clippy::complexity)] mod local {
    #[warn(clippy::identity_op)] #[allow(clippy::identity_op)] fn inner() {}
    #[expect(clippy::identity_op, reason="check")] fn expected() {}
    #[cfg_attr(all(), warn(clippy::identity_op))] fn active() {}
    fn sibling() {}
}
#[cfg_attr(any(), allow(clippy::identity_op))] fn outside() {}"#;
    let changed = format!("// Δ\n{src}");
    let first = ParseRevision::new(src.as_bytes(), Edition::E2024);
    let next = first.update(changed.as_bytes());
    let undo = next.update(src.as_bytes());
    for (text, rev) in [(src, &first), (changed.as_str(), &next), (src, &undo)] {
        let policy =
            SourcePolicy::read(rev.tree(), 4096, |r| text.as_bytes()[..r.start].ends_with(b"all(), ")).unwrap();
        let action = |name| {
            policy
                .at(text.find(name).unwrap(), IDENTITY_OP, &["clippy::complexity"], Warn)
                .unwrap()
        };
        assert_eq!(action("inner"), Decision::Level(Allow));
        assert_eq!(action("sibling"), Decision::Level(Allow));
        assert_eq!(action("active"), Decision::Level(Deny));
        assert_eq!(action("outside"), Decision::Level(Deny));
        let Decision::Expect(range) = action("expected") else {
            panic!("lost expectation")
        };
        assert_eq!(
            text.get(range).unwrap(),
            r#"#[expect(clippy::identity_op, reason="check")]"#
        );
    }
}

/// An attribute sets the level of a rustc lint by its name or by a group, as the pinned rustc applies it.
/// Before, the policy kept no name of such a lint, and each query gave the inherited level.
#[test]
fn rustc_levels() {
    use rsc_lint::clippy::{Decision, SourcePolicy};
    let src = r#"fn f() { let a = 1; #[allow(unused_variables)] let b = 1; #[allow(unused)] { let c = 1; } #[deny(unused)] { let d = 1; } }
#[expect(unused_variables)] fn g() { let e = 1; }
#[allow(unused)] fn h() { let i = 1; #[warn(unused_variables)] let j = 1; }
#[deny(unused_variables)] #[allow(unused)] fn k() { let l = 1; }
#[allow(unused)] #[deny(unused_variables)] fn m() { let n = 1; }
#[allow(r#unused_variables, clippy::all)] fn o() { let p = 1; }
#[allow(dead_code)] fn q() { let r = 1; }"#;
    let tree = parse(src.as_bytes(), rsc_syntax::Edition::E2024);
    let policy = SourcePolicy::read(&tree, 4096, |_| false).unwrap();
    let level = |name: &str| {
        let at = src.find(&format!("let {name}")).unwrap();
        policy.at(at, "unused_variables", &["unused"], Warn).unwrap()
    };
    let expected = [
        ("a", Warn),
        ("b", Allow),
        ("c", Allow),
        ("d", Deny),
        ("i", Allow),
        ("j", Warn),
        ("l", Allow),
        ("n", Deny),
        ("p", Allow),
        ("r", Warn),
    ];
    for (name, expected) in expected {
        assert_eq!(level(name), Decision::Level(expected), "{name}");
    }
    let marker = "#[expect(unused_variables)]";
    let start = src.find(marker).unwrap();
    assert_eq!(level("e"), Decision::Expect(start..start + marker.len()));
}

/// The first item's level must never suppress a manifest warning. Invalid input must not look clean.
#[test]
fn crate_policy() {
    use rsc_lint::{
        CheckError,
        clippy::{Decision, NEGATIVE_FEATURE_NAMES, SourcePolicy},
    };
    use rsc_syntax::{Edition::E2024, parse};
    let tree = parse(b"#[allow(clippy::cargo)] fn item() {}", E2024);
    let rule = NEGATIVE_FEATURE_NAMES;
    let groups = &["clippy::cargo"];
    let p = SourcePolicy::read(&tree, 256, |_| false).unwrap();
    assert_eq!(p.crate_level(rule, groups, Warn), Decision::Level(Warn));
    assert_eq!(p.at(0, rule, groups, Warn), Some(Decision::Level(Allow)));
    assert_eq!(p.at(tree.source().len(), rule, groups, Warn), None);
    let root = parse(b"#![warn(clippy::cargo)] #![deny(clippy::cargo)]", E2024);
    let p = SourcePolicy::read(&root, 256, |_| false).unwrap();
    assert_eq!(p.crate_level(rule, groups, Allow), Decision::Level(Deny));
    assert!(matches!(
        SourcePolicy::read(&tree, 0, |_| false),
        Err(CheckError::Work(_))
    ));
    assert!(matches!(
        SourcePolicy::read(&parse(b"fn (", E2024), 256, |_| false),
        Err(CheckError::Syntax(_))
    ));
}

/// The replacement covers only the name. Missing reasons highlight the entire active payload.
/// A comment before the name hides both spelling checks. The directive still controls later attributes on its item.
#[test]
fn attribute_ranges() {
    use rsc_lint::clippy::SourcePolicy;
    let src = r#"#![allow(dead_code)]
#[allow(unused, reason="ok")] fn one() {}
#[allow(clippy::allow_attributes)] fn two() {}
#[cfg_attr(all(), expect(dead_code))] fn three() {}
#[cfg_attr(any(), allow(dead_code))] fn four() {}
#[allow(clippy::restriction)] fn five() {}
#[/* documented */ allow(dead_code)] fn six() {}
#[/* scoped */ allow(clippy::restriction)] #[allow(dead_code)] fn seven() {}"#;
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2024);
    let policy = SourcePolicy::read(&tree, 4096, |r| src.as_bytes()[..r.start].ends_with(b"all(), ")).unwrap();
    let rows = policy
        .attributes(Deny, Warn, |_| true)
        .map(|f| (f.rule, f.level, src.get(f.range).unwrap()))
        .collect::<Vec<_>>();
    let missing = "clippy::allow_attributes_without_reason";
    assert_eq!(
        rows,
        [
            (missing, Warn, "#![allow(dead_code)]"),
            ("clippy::allow_attributes", Deny, "allow"),
            (missing, Warn, "#[allow(clippy::allow_attributes)]"),
            (missing, Warn, "expect(dead_code)"),
        ]
    );
    assert_eq!(policy.attributes(Deny, Warn, |_| false).count(), 0);
    assert_eq!(policy.attributes(Allow, Allow, |_| true).count(), 0);
}

/// A final command-line allow cannot silence source warnings or forced warnings.
/// A cap must lower a denial without losing either affix or changing the other rule.
#[test]
fn feature_driver_policy() {
    use rsc_lint::{
        Level::Forbid,
        clippy::{
            Decision, NEGATIVE_FEATURE_NAMES as N, REDUNDANT_FEATURE_NAMES as R, RulePolicy, SourcePolicy,
            workspace_features,
        },
    };
    use rsc_syntax::{Edition::E2021, parse};

    let check = |text: &str, initial, cap, forced, active| {
        let tree = parse(text.as_bytes(), E2021);
        let source = SourcePolicy::read(&tree, 1024, |_| active).unwrap();
        let rules = [N, R].map(|name| {
            RulePolicy::new(name, &["clippy::cargo"], initial, Warn).with_limits(cap, forced == Some(name))
        });
        let [negative, redundant] = rules.each_ref().map(|rule| {
            let Decision::Level(level) = rule.crate_level(&source, 0).1 else {
                panic!("{text}")
            };
            level
        });
        let keys = ["_support", "no-", "no_é-support", "with-x-support", "without-std"];
        workspace_features(keys.into_iter(), negative, redundant)
            .map(|hit| (hit.rule, hit.level, hit.suggested))
            .collect::<Vec<_>>()
    };
    let warnings = vec![
        (N, Warn, "é-support"),
        (R, Warn, "no_é"),
        (R, Warn, "x-support"),
        (R, Warn, "with-x"),
    ];
    let deny = "#![deny(clippy::negative_feature_names)]";
    let group = "#![allow(clippy::cargo)]";
    let restore = "#![warn(clippy::negative_feature_names, clippy::redundant_feature_names)]";
    assert_eq!(check("", Warn, Forbid, None, false), warnings);
    assert_eq!(check(deny, Warn, Forbid, None, false)[0], (N, Deny, "é-support"));
    assert_eq!(check(deny, Warn, Warn, None, false), warnings);
    assert_eq!(check(group, Warn, Forbid, None, false), []);
    assert_eq!(check(group, Warn, Forbid, Some(N), false), [(N, Warn, "é-support")]);
    assert_eq!(
        check(
            "#![cfg_attr(any(), allow(clippy::redundant_feature_names))]",
            Warn,
            Forbid,
            None,
            false
        ),
        warnings
    );
    assert_eq!(
        check(
            "#![cfg_attr(all(), allow(clippy::redundant_feature_names))]",
            Warn,
            Forbid,
            None,
            true
        ),
        warnings[..1]
    );
    assert_eq!(check("", Allow, Forbid, None, false), []);
    assert_eq!(check(restore, Allow, Forbid, None, false), warnings);
}

/// A match arm can end without a comma. An explicit marker covers one field or argument.
/// A nested override must not outlive its statement or hide the following arm.
#[test]
fn member_policy() {
    use rsc_lint::clippy::{Decision, SourcePolicy};
    let src = br#"fn f(v:i32) {
        let p = Point { #[allow(clippy::identity_op)] x: v + 0, y: v + 0 };
        call(#[allow(clippy::identity_op)] (v + 0), v + 0);
        call(#[allow(clippy::identity_op)] v + 0, v + 0);
        match v {
            #[allow(clippy::identity_op)]
            0 => { #[warn(clippy::identity_op)] let x = v + 0; x + 0 }
            1 => v + 0,
            #[allow(clippy::identity_op)] 2 => v + 0,
            _ => v + 0,
        }
    }"#;
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2024);
    let policy = SourcePolicy::read(&tree, 4096, |_| false).unwrap();
    let decisions = tree
        .root()
        .operators()
        .filter(|op| op.text() == b"+")
        .map(|op| policy.at(op.range().start, IDENTITY_OP, &[], Warn).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        decisions,
        [Allow, Warn, Allow, Warn, Warn, Warn, Warn, Allow, Warn, Allow, Warn].map(Decision::Level)
    );
}

/// The stock fixture must preserve the configured binding and integer comparison at their original sites.
/// An inert workspace expectation must leave all three Clippy levels intact.
#[test]
fn stock_controls() {
    use rsc_lint::clippy::{Decision, SourcePolicy};
    let src = include_str!("fixtures/stock/suppressions.rs");
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2021);
    let policy = SourcePolicy::read(&tree, 4096, |_| false).unwrap();
    for (rule, site) in [
        ("clippy::disallowed_names", "configuration_probe: i32"),
        ("clippy::eq_op", "== configuration_probe"),
        (IDENTITY_OP, "+ 0"),
    ] {
        let at = src.find(site).unwrap();
        assert_eq!(policy.at(at, rule, &[], Deny), Some(Decision::Level(Deny)), "{rule}");
    }
}

#[path = "clippy/config.rs"]
mod config;

#[path = "clippy/expansion.rs"]
mod expansion;

#[path = "fixtures/spelling.rs"]
mod spelling;

#[path = "fixtures/batches.rs"]
mod batches;
#[path = "fixtures/cases.rs"]
mod cases;
#[path = "fixtures/corpus.rs"]
mod corpus;
#[path = "fixtures/probes.rs"]
mod probes;
#[path = "clippy/reachability.rs"]
mod reachability;
#[path = "clippy/recorded.rs"]
mod recorded;
#[path = "clippy/remaining.rs"]
mod remaining;
#[path = "clippy/batches.rs"]
mod resolved;
#[path = "clippy/verified.rs"]
mod verified;

#[path = "fixtures/structure.rs"]
mod structure;

#[path = "fixtures/methods.rs"]
mod methods;

#[path = "fixtures/attributes.rs"]
mod attributes;

fn source_finding(hit: rsc_lint::clippy::SourceMatch<'_>) -> spelling::Finding {
    assert_eq!(hit.note, spelling::note(hit.rule));
    spelling::Finding {
        range: hit.range.clone(),
        rule: hit.rule,
        message: hit.message.to_string(),
        advice: hit.advice.as_ref().map(|(level, text)| (*level, text.to_string())),
        related: hit
            .related
            .as_ref()
            .map(|(span, text)| (span.clone(), text.to_string())),
        edits: hit.edits(),
    }
}

/// The tree that the package check reads: the group of a standard macro holds the nodes of its arguments.
fn parse(source: &[u8], edition: rsc_syntax::Edition) -> rsc_syntax::SyntaxTree<'_> {
    rsc_syntax::parse(source, edition).open(|_| true)
}

/// Compare two lists of findings by place, rule and message. The native check can report its rules in another order than
/// the driver.
fn same(mut actual: Vec<spelling::Finding>, mut expected: Vec<spelling::Finding>, label: &str) {
    for rows in [&mut actual, &mut expected] {
        rows.sort_by(|a, b| {
            let key = |h: &spelling::Finding| (h.range.start, h.range.end, h.rule);
            key(a).cmp(&key(b)).then_with(|| a.message.cmp(&b.message))
        });
    }
    for (found, row) in actual.iter().zip(&expected) {
        assert_eq!(found, row, "{label}");
    }
    assert_eq!(actual.len(), expected.len(), "{label}: {actual:?}");
}

/// Compare each attribute rule with the group. Keep overlapping findings in order and exclude inactive payloads.
/// An automatic rewrite must retain the comment before the inner directive.
#[test]
fn attribute_suite() {
    use rsc_lint::clippy::{AttributeChecks, Decision, RulePolicy};
    let expected = attributes::expected(true);
    let selected: std::collections::BTreeSet<_> = expected.iter().map(|m| m.rule).collect();
    for edition in [rsc_syntax::Edition::E2021, rsc_syntax::Edition::E2024] {
        let src = attributes::SOURCE.as_bytes();
        let tree = rsc_syntax::parse(src, edition);
        assert_eq!(tree.diagnostics(), &[]);
        let collect = |only: Option<&str>| {
            let checks = AttributeChecks::new(|name| only.map_or_else(|| selected.contains(name), |rule| name == rule));
            let (policy, hits) = checks
                .check(&tree, 4096, (1, 102), |r| {
                    !src[..r.start].ends_with(b"cfg_attr(any(), ")
                })
                .expect("fixture policy");
            hits.into_iter()
                .filter_map(|hit| {
                    let entry = rsc_lint::catalog::clippy(hit.rule).expect("pinned attribute rule");
                    let rule = RulePolicy::new(entry.name, entry.groups, Warn, Warn).with_limits(Warn, false);
                    let decision = rule.at(&policy, 0, hit.site).expect("attribute site").decision().1;
                    if decision == Decision::Level(Allow) {
                        return None;
                    }
                    assert_eq!(decision, Decision::Level(Warn));
                    Some(source_finding(hit))
                })
                .collect::<Vec<_>>()
        };
        let grouped = collect(None);
        assert_eq!(grouped.len(), expected.len());
        for (actual, wanted) in grouped.iter().zip(&expected) {
            assert_eq!(actual, wanted)
        }
        for &name in &selected {
            assert!(
                collect(Some(name))
                    .iter()
                    .eq(expected.iter().filter(|m| m.rule == name)),
                "{name}"
            );
        }
    }
}

/// An older minimum version cannot use tool attributes, expectations or lint reasons.
/// A version gate on those policies must leave an unrelated conditional warning active.
#[test]
fn attribute_versions() {
    use rsc_lint::clippy::AttributeChecks;
    let src = b"#[cfg_attr(rustfmt, rustfmt_skip)] #[cfg(all(test))] #[allow(unused)] fn f() {}";
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2018);
    let checks = AttributeChecks::new(|_| true);
    let names = |minor| {
        checks
            .check(&tree, 512, (1, minor), |_| true)
            .expect("valid attribute list")
            .1
            .into_iter()
            .map(|m| m.rule)
            .collect::<Vec<_>>()
    };
    let fmt = "clippy::deprecated_cfg_attr";
    let cfg = "clippy::non_minimal_cfg";
    assert_eq!(names(29), [cfg]);
    assert_eq!(names(30), [fmt, cfg]);
    assert_eq!(names(80), [fmt, cfg]);
    assert_eq!(
        names(81),
        [
            fmt,
            cfg,
            "clippy::allow_attributes",
            "clippy::allow_attributes_without_reason"
        ]
    );
}

/// Clippy compares the lint attributes of one item, field or arm. Two fields of a struct expression each keep their
/// own `allow` (pyo3), and the condition of a `cfg_attr` is not evaluated here (memchr). A function keeps its finding.
#[test]
fn duplicated_attribute_owners() {
    use rsc_lint::clippy::AttributeChecks;
    let src =
        b"#![cfg_attr(miri, allow(dead_code))]\n#![cfg_attr(unix, allow(dead_code))]\nfn f() -> S {\n    S {\n        #[allow(deprecated)]\n        a: g(),\n        #[allow(deprecated)]\n        b: g(),\n    }\n}\n#[warn(unused)]\n#[warn(unused)]\nfn h() {}\n";
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2021);
    let checks = AttributeChecks::new(|name| name == "clippy::duplicated_attributes");
    let found: Vec<_> = checks
        .check(&tree, 4096, (1, 90), |_| true)
        .expect("valid attribute list")
        .1
        .into_iter()
        .map(|m| (m.rule, m.range))
        .collect();
    let second = src.len() - "unused)]\nfn h() {}\n".len();
    assert_eq!(found, [("clippy::duplicated_attributes", second..second + 6)]);
}

/// `#[repr(Rust)]` is stable since Rust 1.74, and the pinned driver reports an unqualified `packed` only from there
/// (aho-corasick declares 1.60).
#[test]
fn repr_packed_version() {
    use rsc_lint::clippy::AttributeChecks;
    let src = b"#[repr(packed)]\nstruct S {\n    a: u8,\n}\n";
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2021);
    let checks = AttributeChecks::new(|name| name == "clippy::repr_packed_without_abi");
    let count = |minor| {
        checks
            .check(&tree, 4096, (1, minor), |_| true)
            .expect("valid attribute list")
            .1
            .len()
    };
    assert_eq!(count(73), 0);
    assert_eq!(count(74), 1);
}

/// A local method must stay silent. An outer call must preserve an inner warning.
/// Keep each primary range, binding note and partial edit. Withhold a change that can remove a panic or a comment.
/// A float comparison and a small literal address must not take the integer and aligned pointer replacements.
#[test]
fn method_calls_match_driver() {
    for edition in [rsc_syntax::Edition::E2021, rsc_syntax::Edition::E2024] {
        compare_methods(edition);
    }
}

fn compare_methods(edition: rsc_syntax::Edition) {
    let expected = methods::expected(true);
    let mut got = Vec::new();
    with_checked(
        &Case::new(methods::SOURCE, edition),
        |rule| expected.iter().any(|f| f.rule == rule),
        |hit| {
            got.push(source_finding(hit));
        },
    );
    for (got, expected) in got.iter().zip(&expected) {
        assert_eq!(got, expected);
    }
    assert_eq!(got.len(), expected.len());
}

/// The findings of some rules on a crate of one file, in the order of the source.
fn check(root: rsc_syntax::SyntaxNode<'_>, selected: impl Fn(&str) -> bool) -> Vec<spelling::Finding> {
    check_with(root, "", selected)
}

/// As [`check`], with the text of a `clippy.toml`.
fn check_with(
    root: rsc_syntax::SyntaxNode<'_>,
    config: &str,
    selected: impl Fn(&str) -> bool,
) -> Vec<spelling::Finding> {
    let mut found = Vec::new();
    let case = Case {
        config,
        ..Case::new(str::from_utf8(root.source()).expect("UTF-8 fixture"), root.edition())
    };
    with_checked(&case, selected, |hit| found.push(source_finding(hit)));
    found
}

/// A crate and the facts of its host. The crate can use the crate `ext`, which has no record.
struct Case<'a> {
    source: &'a str,
    /// The other files of the crate.
    files: &'a [(&'a str, &'a str)],
    edition: rsc_syntax::Edition,
    cfg: &'a dyn Fn(&str, Option<&str>) -> Option<bool>,
    /// The text of the `clippy.toml`.
    config: &'a str,
    /// The marked format macros of the dependencies.
    macros: &'a [&'a str],
}

impl<'a> Case<'a> {
    fn new(source: &'a str, edition: rsc_syntax::Edition) -> Self {
        Self {
            source,
            files: &[],
            edition,
            cfg: &|_, _| Some(false),
            config: "",
            macros: &[],
        }
    }
}

/// Give each finding of the crate check to `visit`, in the order of the source.
fn with_checked(
    case: &Case<'_>,
    selected: impl Fn(&str) -> bool,
    visit: impl FnMut(rsc_lint::clippy::SourceMatch<'_>),
) {
    use rsc_lint::clippy::{
        config::ClippyConfig,
        verified::{Package, check_crate},
    };
    use rsc_resolve::{Input, expand::Expanded};
    let input = Input {
        edition: case.edition,
        crates: &["ext"],
        cfg: case.cfg,
    };
    let load = |path: &str| {
        let text = case.files.iter().find(|(p, _)| *p == path).map(|(_, text)| *text);
        text.or_else(|| (path == "lib.rs").then_some(case.source))
            .map(str::as_bytes)
    };
    let expanded = Expanded::read("case", "lib.rs", input, load, || false).expect("a crate");
    let (facts, code) = (expanded.written(), expanded.facts());
    let (config, problems) = ClippyConfig::read(case.config.as_bytes());
    assert_eq!(problems, []);
    let package = Package {
        minor: u32::MAX,
        patch: 0,
        config: &config,
        crates: input.crates,
        macros: case.macros,
    };
    let level = |e: rsc_lint::catalog::Entry<'_>| if selected(e.name) { Warn } else { Allow };
    let (code, store) = (rsc_analysis::Source::new(&code), rsc_analysis::store::Store::standard());
    let found = check_crate(&facts, &code, store, &package, level).into_iter();
    let mut hits: Vec<_> = found.map(|(_, hit)| hit.expect("a readable file").1).collect();
    hits.sort_by_key(|hit| (hit.range.start, std::cmp::Reverse(hit.range.end)));
    hits.into_iter().for_each(visit);
}

/// Preserve exact gaps, spelling ranges and ordered edits. Never erase comments, remove raw prefixes or close a literal early.
/// Parameter edits need a borrow check. A competing field policy must leave tuple edits active.
/// A group suppression must preserve the other finding on the same literal. A denial must respect the warning cap.
/// Keep both field warnings at the same bytes. A method visibility must not hide a free item in its body.
/// Keep each nested assignment. Withhold deletions that discard comments or a tuple separator.
/// Keep imports for later self paths. A public reexport can make the driver's deletion fail to compile.
/// Public modules also exclude their private children from the single-component rule.
/// Keep the semantics note on a self import. Renaming a type must preserve any warning about its original name.
/// Group adjacent documentation tabs. Ignore escaped backslashes and keep both interpretations of an apparent octal escape.
/// The null interpretation must preserve each original byte, including a single digit after the null.
/// Keep raw field identifiers. Reject field and rounding replacements that erase comments.
/// Check function arguments and local bindings separately from closure parameters and conditional patterns.
/// Elide only redundant static lifetimes. Keep the reference type, comments and function lifetimes intact.
/// A default handles an absent environment variable. A forced unwrap does not.
/// Check tail expressions and expanded items before unit returns. Only the forwarded item keeps an automatic parentheses edit.
/// A suspected field typo needs review. Nest only alternatives with the same constructor and preserve comments.
/// A one-element tuple and a unit statement cannot take a final unit expression's deletion.
/// Deleting a return type must keep the newline that ends a comment before the arrow.
/// Group gaps across attributes without deleting comments. Ignore a blank line inside a block comment.
/// A negated test condition must exclude tests. An alternative can keep both builds active.
/// A strict comparison can remove an overflow panic. An inclusive range must preserve the comment between its bounds.
/// Link both occurrences of a split bound. Move only complete bounds and preserve comments and receiver lifetimes.
/// A predicate outside a conditional parameter can name a type that another configuration removes.
/// A mutable binding to a reference cannot become a mutable borrow.
#[test]
fn source_spellings() {
    for edition in [rsc_syntax::Edition::E2021, rsc_syntax::Edition::E2024] {
        compare_source(spelling::SOURCE, &spelling::expected(true), edition);
    }
}

fn compare_source(source: &str, expected: &[spelling::Finding], edition: rsc_syntax::Edition) {
    use rsc_lint::clippy::{AttributeChecks, Decision, RulePolicy, SourceChecks};
    let src = source.as_bytes();
    let tree = rsc_syntax::parse(src, edition);
    assert_eq!(tree.diagnostics(), &[]);
    let selected: std::collections::BTreeSet<_> = expected.iter().map(|m| m.rule).collect();
    let (policy, conditions) = AttributeChecks::new(|name| selected.contains(name))
        .check(&tree, src.len(), (1, 102), |r| {
            !src[..r.start].ends_with(b"cfg_attr(any(), ")
        })
        .expect("fixture policy");
    let level = |name, site| {
        let entry = rsc_lint::catalog::clippy(name).expect("pinned source rule");
        let initial = if selected.contains(name) { Warn } else { entry.default };
        let rule = RulePolicy::new(entry.name, entry.groups, initial, Warn).with_limits(Warn, false);
        rule.at(&policy, 0, site)
            .expect("source policy at the rule site")
            .decision()
            .1
    };
    let visible = |m: rsc_lint::clippy::SourceMatch<'_>| {
        let decision = level(m.rule, m.site);
        if decision == Decision::Level(Allow) {
            return None;
        }
        assert_eq!(decision, Decision::Level(Warn), "{}", m.rule);
        Some(source_finding(m))
    };
    // The library fixture starts with one attribute rule. Its pass also supplies the shared policy.
    let conditions = conditions.into_iter().filter_map(visible).collect::<Vec<_>>();
    let expected = expected
        .strip_prefix(conditions.as_slice())
        .expect("initial attribute findings");
    let collect = |only: Option<&str>| {
        let include = |name| only.map_or_else(|| selected.contains(name), |rule| rule == name);
        let mut got = Vec::new();
        let mut late = Vec::new();
        let mut checks =
            SourceChecks::new(NumericOptions::default(), false, "crates/rsc-lint/tests/fixtures/stock").select(include);
        let enabled = |name, at| level(name, at) != Decision::Level(Allow);
        for node in tree.root().descendants() {
            checks.visit(node, enabled, |m| {
                if include(m.rule) {
                    let batch = if m.late { &mut late } else { &mut got };
                    batch.extend(visible(m));
                }
            });
        }
        got.extend(expansion::macro_contexts(&tree, include));
        got.extend(late);
        got
    };
    let grouped = collect(None);
    assert_eq!(grouped.len(), expected.len());
    for (actual, wanted) in grouped.iter().zip(expected) {
        assert_eq!(actual, wanted);
    }
    for &name in selected
        .iter()
        .filter(|&&name| !conditions.iter().any(|hit| hit.rule == name))
    {
        let individual = collect(Some(name));
        assert!(
            individual.iter().eq(grouped.iter().filter(|m| m.rule == name)),
            "{name}"
        );
    }
}

/// An allowed plain-string rule leaves the hash rule active. The one-hash option cannot remove a required delimiter.
#[test]
fn raw_string_preferences() {
    use rsc_lint::clippy::raw_string;
    let src = br####"pub fn run() {
    let _ = (r#"\d+"#, r###"wea ther"###, r###"a"##b"###);
}
"####;
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    let edits = |plain| {
        tree.root()
            .literals()
            .filter_map(|lit| {
                let hit = raw_string(lit, plain, true)?;
                Some((hit.rule, lit.range(), hit.removals().collect::<Vec<_>>()))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        edits(false),
        [("clippy::needless_raw_string_hashes", 38..55, vec![40..42, 52..54])]
    );
    assert_eq!(
        edits(true),
        [("clippy::needless_raw_strings", 38..55, vec![38..42, 52..55])]
    );
}

/// A multibyte name before an array must not shift the column test. Insertion points still use physical bytes.
#[test]
fn continuation_columns() {
    let source = "fn f() {\r\n    let é = [8\r\n              -2];\r\n    let ü = [7\r\n             -3];\r\n}";
    let tree = rsc_syntax::parse(source.as_bytes(), rsc_syntax::Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    let mut sites = Vec::new();
    for node in tree.root().descendants() {
        rsc_lint::clippy::formatting(node, |m| sites.push((m.rule, m.range)));
    }
    let at = source.find("7\r\n").unwrap() + 1;
    assert_eq!(sites, [("clippy::possible_missing_comma", at..at)]);
}

/// The representation threshold includes its endpoint. Disabling fraction length checks must preserve grouping and integer checks.
#[test]
fn numeric_options() {
    let source = b"fn f(){(255, 256, 257, 1024, 1025, 1.123456, 1_234.123456, 1.12345_6, 123456.0, 1.123_456);}";
    let tree = rsc_syntax::parse(source, rsc_syntax::Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    let changes = |options| {
        let mut found = Vec::new();
        let mut checks = rsc_lint::clippy::SourceChecks::new(options, false, "");
        for node in tree.root().descendants() {
            checks.visit(
                node,
                |_, _| true,
                |hit| {
                    let rule = hit.rule;
                    let [(range, mode, replacement)] = <[_; 1]>::try_from(hit.edits()).unwrap();
                    assert_eq!(mode, "MaybeIncorrect");
                    found.push((str::from_utf8(&source[range]).unwrap(), rule, replacement));
                },
            );
        }
        found
    };
    let hex = "clippy::decimal_literal_representation";
    let long = "clippy::unreadable_literal";
    let wide = ("1.12345_6", "clippy::large_digit_groups", "1.123_456".to_owned());
    let integer = ("123456.0", long, "123_456.0".to_owned());
    assert_eq!(
        changes(NumericOptions::default()),
        [
            ("1.123456", long, "1.123_456".into()),
            ("1_234.123456", long, "1_234.123_456".into()),
            wide.clone(),
            integer.clone(),
        ]
    );
    assert_eq!(
        changes(NumericOptions {
            threshold: 256,
            lint_fractions: false
        }),
        [
            ("256", hex, "0x0100".into()),
            ("1024", hex, "0x0400".into()),
            (
                "1_234.123456",
                "clippy::inconsistent_digit_grouping",
                "1_234.123_456".into()
            ),
            wide,
            integer,
        ]
    );
}

/// A child can override a rule without resetting the parent's warnings group.
/// Applying the group at the declaration loses the original rule and can assign an expectation to the wrong file.
#[test]
fn external_levels() {
    use rsc_lint::clippy::{Decision, RulePolicy, SourcePolicy};
    use rsc_syntax::{Edition::E2024, parse};

    let root = parse(b"#![deny(warnings)] #[expect(clippy::complexity)] mod inner;", E2024);
    let inner = parse(
        b"pub fn first() {} #[warn(clippy::identity_op)] pub fn second() {}",
        E2024,
    );
    let parent = SourcePolicy::read(&root, 512, |_| false).unwrap();
    let child = SourcePolicy::read(&inner, 512, |_| false).unwrap();
    let rule = RulePolicy::new(IDENTITY_OP, &["clippy::complexity"], Warn, Warn);
    let inherited = rule.at(&parent, 7, root.source().len() - 1).unwrap();
    let (file, action) = inherited.at(&child, 8, 0).unwrap().decision();
    let Decision::Expect(marker) = action else {
        panic!("lost the parent expectation")
    };
    assert_eq!(file, Some(7));
    assert_eq!(&root.source()[marker], b"#[expect(clippy::complexity)]");
    let last = inner.source().len() - 1;
    assert_eq!(
        inherited.at(&child, 8, last).unwrap().decision(),
        (Some(7), Decision::Level(Deny))
    );
    assert!(inherited.at(&child, 8, last + 1).is_none());
}

/// The compiler disables warning output for `-A warnings`. A child can still raise a warning to an error.
#[test]
fn command_line_warnings() {
    use rsc_lint::clippy::{Decision, RulePolicy, SourcePolicy};
    use rsc_syntax::{Edition::E2024, parse};

    let tree = parse(b"#[warn(warnings)] fn first() {} #[deny(warnings)] fn last() {}", E2024);
    let policy = SourcePolicy::read(&tree, 512, |_| false).unwrap();
    let rule = RulePolicy::new(IDENTITY_OP, &[], Warn, Allow);
    assert_eq!(
        rule.at(&policy, 1, 0).unwrap().decision(),
        (None, Decision::Level(Allow))
    );
    let package = RulePolicy::new(rsc_lint::clippy::NEGATIVE_FEATURE_NAMES, &[], Warn, Deny);
    assert_eq!(package.crate_level(&policy, 1), (None, Decision::Level(Deny)));
    assert_eq!(
        rule.at(&policy, 1, tree.source().len() - 1).unwrap().decision(),
        (Some(1), Decision::Level(Deny))
    );
}

/// A command-line cap lowers a source denial. A forced warning survives even a dependency cap and an expectation.
#[test]
fn driver_limits() {
    use rsc_lint::clippy::{Decision, RulePolicy, SourcePolicy};
    use rsc_syntax::{Edition::E2024, parse};

    let tree = parse(
        b"#![deny(warnings)] #[expect(clippy::complexity)] pub fn f(x:i32)->i32{x+0}",
        E2024,
    );
    let file = SourcePolicy::read(&tree, 512, |_| false).unwrap();
    let rule = RulePolicy::new(IDENTITY_OP, &["clippy::complexity"], Warn, Warn);
    assert_eq!(
        rule.clone().with_limits(Warn, false).crate_level(&file, 0),
        (None, Decision::Level(Warn))
    );
    let site = tree.source().len() - 3;
    let forced = rule.with_limits(Allow, true).at(&file, 0, site).unwrap();
    assert_eq!(forced.decision(), (None, Decision::Level(Warn)));
    let quiet = RulePolicy::new(IDENTITY_OP, &[], Warn, Allow).with_limits(Warn, false);
    assert_eq!(quiet.crate_level(&file, 0), (None, Decision::Level(Allow)));
}

/// A parent can deny warnings while a child restores them. Flattening the inherited levels mislabels one of these findings.
/// Clippy offers a replacement only for the authored name. An expansion can still lack a reason.
#[test]
fn inherited_attribute_levels() {
    use rsc_lint::clippy::{AttributeMatch, Decision, RulePolicy, SourcePolicy};
    use rsc_syntax::{Edition::E2024, parse};

    let parent = parse(b"#[deny(warnings)] mod child;", E2024);
    let child = parse(
        b"#[allow(dead_code)] fn f() {} #[warn(warnings)] #[allow(dead_code)] fn g() {}",
        E2024,
    );
    let root = SourcePolicy::read(&parent, 512, |_| false).unwrap();
    let source = SourcePolicy::read(&child, 512, |_| false).unwrap();
    let findings = source
        .attribute_matches(|_| true)
        .map(|m| {
            let action = RulePolicy::new(m.rule, &["clippy::restriction"], Warn, Warn)
                .at(&root, 0, 18)
                .unwrap()
                .at(&source, 1, m.range.start)
                .unwrap()
                .decision()
                .1;
            (action, m.suggestion(), m.range)
        })
        .collect::<Vec<_>>();
    let edit = Some(("MachineApplicable", "expect"));
    assert_eq!(
        findings,
        [
            (Decision::Level(Deny), edit, 2..7),
            (Decision::Level(Deny), None, 0..19),
            (Decision::Level(Warn), edit, 50..55),
            (Decision::Level(Warn), None, 48..67),
        ]
    );
    let expansion = parse(b"m! { #[allow(dead_code)] #[/*x*/allow(dead_code)] }", E2024);
    let m = AttributeMatch::expanded(&expansion, "allow", 5..24, false).unwrap();
    assert_eq!(m.rule, "clippy::allow_attributes_without_reason");
    assert_eq!(m.range, 5..24);
    assert_eq!(m.suggestion(), None);
    assert!(AttributeMatch::expanded(&expansion, "allow", 25..49, false).is_none());
    assert!(AttributeMatch::expanded(&expansion, "allow", 5..24, true).is_none());
    assert!(AttributeMatch::expanded(&expansion, "warn", 5..24, false).is_none());
}

/// An unknown Clippy name must not silence an unrelated warning or lower a denied warning.
#[test]
fn warnings_keep_their_namespace() {
    use rsc_lint::clippy::{Decision, SourcePolicy};
    use rsc_syntax::{Edition::E2024, parse};

    let source = b"#![deny(warnings)] #[allow(clippy::warnings)] fn f(x:i32)->i32{x+0}";
    let tree = parse(source, E2024);
    let policy = SourcePolicy::read(&tree, 1000, |_| false).unwrap();
    let op = source.iter().position(|&byte| byte == b'+').unwrap();
    assert_eq!(policy.at(op, IDENTITY_OP, &[], Warn), Some(Decision::Level(Deny)));
}

/// The pinned rules read the minimum Rust version: field shorthand needs 1.17 and an inclusive range 1.26. Before, a
/// package that states Rust 1.0 got the shorthand (corpus run 101: autocfg, 6 findings). The default is the newest.
#[test]
fn source_minimum_version() {
    use rsc_lint::clippy::SourceChecks;
    let src = "fn f(a: u8, c: char) -> bool {\n    let _ = S { a: a };\n    let _ = 'a'..'z';\n    match c {\n        'a'..'z' => true,\n        _ => false,\n    }\n}\n";
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2021);
    let rows = |checks: SourceChecks| {
        let mut checks =
            checks.select(|rule| rule == "clippy::redundant_field_names" || rule == "clippy::almost_complete_range");
        let mut rows = Vec::new();
        for node in tree.root().descendants() {
            checks.visit(
                node,
                |_, _| true,
                |hit| {
                    let rule = hit.rule;
                    rows.push((
                        rule,
                        hit.edits().into_iter().map(|(_, _, text)| text).collect::<Vec<_>>(),
                    ));
                },
            );
        }
        rows
    };
    let range = "clippy::almost_complete_range";
    assert_eq!(
        rows(SourceChecks::default().minimum(16)),
        [(range, vec![]), (range, vec!["...".to_owned()])]
    );
    assert_eq!(
        rows(SourceChecks::default()),
        [
            ("clippy::redundant_field_names", vec!["a".to_owned()]),
            (range, vec!["..=".to_owned()]),
            (range, vec!["..=".to_owned()])
        ]
    );
}

/// `clippy::all` selects each default rule, as the wit-bindgen output `#[allow(unused_unsafe, clippy::all)]` does.
/// The policy read only the canonical groups, so wasip2 and wasip3 gave 22 warnings that the driver allows.
/// A rule outside the default group keeps its level.
#[test]
fn all_group() {
    use rsc_lint::clippy::{Decision, SourcePolicy};
    use rsc_syntax::{Edition::E2024, parse};

    let source = b"#[allow(unused_unsafe, clippy::all)] fn f() { (1); }";
    let tree = parse(source, E2024);
    let policy = SourcePolicy::read(&tree, 1000, |_| false).unwrap();
    let at = source.windows(3).position(|w| w == b"(1)").unwrap();
    let style = ["clippy::default", "clippy::style"];
    assert_eq!(
        policy.at(at, "clippy::double_parens", &style, Warn),
        Some(Decision::Level(Allow))
    );
    assert_eq!(
        policy.at(at, "clippy::doc_markdown", &["clippy::pedantic"], Warn),
        Some(Decision::Level(Warn))
    );
}

// The level of a package check that no build has read. Each condition of the crate is unknown.
fn unconditional(
    rule: &rsc_lint::clippy::RulePolicy<'_>,
    tree: &rsc_syntax::SyntaxTree<'_>,
) -> Option<rsc_lint::clippy::CrateLevel> {
    let policy = rsc_lint::clippy::CratePolicy::read(tree, 512, |_| None).expect("bounded source")?;
    policy.level(rule)
}

/// A build-free comparison cannot assume a crate condition or let the first item silence the whole crate.
#[test]
fn package_directives_without_build() {
    use rsc_lint::clippy::{CrateLevel, Decision, LevelLimit, NEGATIVE_FEATURE_NAMES, RulePolicy};
    use rsc_syntax::{Edition::E2024, parse};
    let rule = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Allow, Deny);
    let decide = |bytes: &[u8]| unconditional(&rule, &parse(bytes, E2024));
    // The cap changes the result. Clients still need the source that requested a denial.
    let case = parse(b"#![deny(clippy::cargo)]", E2024);
    assert_eq!(
        unconditional(&rule.clone().with_limits(Warn, false), &case),
        Some(CrateLevel {
            limit: Some(LevelLimit::Cap),
            decision: Decision::Level(Warn),
            selector: Some(8..21),
        })
    );
    // Unknown test mode changes a normal rule. It cannot silence a forced warning.
    let conditional = parse(b"#![cfg_attr(test, allow(clippy::cargo))]", E2024);
    assert_eq!(
        unconditional(&rule.clone().with_limits(Allow, true), &conditional),
        Some(CrateLevel {
            limit: None,
            decision: Decision::Level(Warn),
            selector: None,
        })
    );
    // Conditional documentation and language features cannot change a level. A second payload can.
    let baseline = decide(b"#![warn(clippy::cargo)]");
    assert!(baseline.is_some());
    assert_eq!(
        decide(
            br#"#![warn(clippy::cargo)]
            #![cfg_attr(unstable, cfg_attr(not(test), feature(lang_items), no_core))]
            #![cfg_attr(rustbuild, unstable(feature = "rustc_private", issue = "27812"))]
            #![cfg_attr(clippy, clippy::msrv = "1.77")]
            #![cfg_attr(miri, allow(dead_code, unused_macros), deny(clippy::complexity))]
            #![warn(rustdoc::broken_intra_doc_links, rustc::default_hash_types)]
            #![cfg_attr(linux_raw, deny(unsafe_code))]
            #![cfg_attr(not(doctest), doc = include_str!("../README.md"))]"#
        ),
        baseline
    );
    assert_eq!(
        decide(
            br#"#![warn(clippy::cargo)]
            #![cfg_attr(any(test, docsrs), feature(doc_cfg), doc(cfg(test)),)]
            #![cfg_attr(not(feature = "std"), no_std, doc = "allow(warnings), cfg(x)")]
        "#
        ),
        baseline
    );
    for source in [
        "#![cfg_attr(test, no_std, allow(clippy::cargo))]",
        "#![warn(clippy::cargo)] #![cfg_attr(test, feature(doc_cfg), /* level */ r#deny(warnings))]",
        "#![cfg_attr(test, doc(hidden), cfg(any()))] #![deny(clippy::cargo)]",
        "#![cfg_attr(test, cfg_attr(docsrs, expect(clippy::cargo)))]",
        "#![cfg_attr(test, other::doc(hidden))]",
        r#"#![cfg_attr(clippy, clippy::msrv = "1.77", deny(clippy::cargo))]"#,
        r#"#![cfg_attr(test, unstable(feature = "f", issue = "1"), forbid(clippy::cargo))]"#,
        r#"#![cfg_attr(test, other::msrv = "1.77")]"#,
        r#"#![cfg_attr(test, clippy::other = "1.77")]"#,
        r#"#![cfg_attr(test, clippy::msrv = include_str!("version"))]"#,
        "#![cfg_attr(test, plugin(clippy))]",
        "#![cfg_attr(miri, allow(dead_code, clippy::negative_feature_names))]",
        "#![cfg_attr(test, cfg_attr(extra, warn(warnings)))] #![warn(clippy::cargo)]",
        "#![cfg_attr(test, doc = include_str!(\"x\"), deny(clippy::cargo))]",
        "#![cfg_attr(test, allow(unknown::path::syntax))]",
    ] {
        assert_eq!(decide(source.as_bytes()), None, "{source}");
    }
    assert_eq!(
        decide(b"#![warn(clippy::cargo)] #[cfg_attr(test, allow(clippy::cargo))] fn f() {}"),
        Some(CrateLevel {
            limit: Some(LevelLimit::Warnings),
            decision: Decision::Level(Deny),
            selector: Some(8..21)
        })
    );
    assert_eq!(
        decide(b"#![deny(clippy::negative_feature_names)]"),
        Some(CrateLevel {
            limit: None,
            decision: Decision::Level(Deny),
            selector: Some(8..38)
        })
    );
    assert_eq!(
        decide(b"#![deny(warnings)] #![warn(clippy::cargo)]"),
        Some(CrateLevel {
            limit: None,
            decision: Decision::Level(Deny),
            selector: Some(8..16)
        })
    );
    assert_eq!(decide(b"#![cfg_attr(test, warn(clippy::cargo))]"), None);
    // A conditional warnings group cannot activate a disabled lint. A later warn can make the group relevant.
    for source in [
        "#![cfg_attr(test, deny(warnings))]",
        "#![cfg_attr(test, cfg_attr(extra, warn(warnings)))]",
        "#![cfg_attr(test, deny(warnings))] #![warn(clippy::redundant_feature_names)]",
    ] {
        assert_eq!(
            decide(source.as_bytes()),
            Some(CrateLevel {
                limit: None,
                decision: Decision::Level(Allow),
                selector: None,
            }),
            "{source}"
        );
    }
    assert_eq!(
        decide(b"#![cfg_attr(test, deny(warnings))] #![warn(clippy::cargo)]"),
        None
    );
    assert_eq!(
        decide(b"#![deny(clippy::negative_feature_names)] #![cfg_attr(test, allow(warnings))]"),
        Some(CrateLevel {
            limit: None,
            decision: Decision::Level(Deny),
            selector: Some(8..38),
        })
    );
    assert_eq!(
        decide(b"#![cfg_attr(test, forbid(warnings))] #![allow(warnings)]"),
        None
    );
    assert_eq!(
        decide(b"#![forbid(warnings)] #![cfg_attr(test, allow(warnings))]"),
        None
    );
    assert_eq!(decide(b"#![cfg(unix)] #![deny(clippy::cargo)]"), None);
    assert_eq!(
        decide(b"#![forbid(clippy::negative_feature_names)] #![allow(clippy::cargo)]"),
        None
    );
}

/// Rust permits a source override of a forbidden group. Only a direct prohibition makes the override an error.
/// A later denial can supply the location without removing the prohibition.
#[test]
fn forbidden_groups_and_rules() {
    use rsc_lint::clippy::{CrateLevel, Decision, NEGATIVE_FEATURE_NAMES, RulePolicy};
    use rsc_syntax::{Edition::E2024, parse};
    let rule = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Warn, Warn);
    let decide = |bytes: &[u8]| unconditional(&rule, &parse(bytes, E2024));
    for (source, level, selector) in [
        (
            "#![forbid(clippy::cargo)]\n#![allow(clippy::negative_feature_names)]",
            Allow,
            35..65,
        ),
        (
            "#![forbid(warnings)]\n#![allow(clippy::negative_feature_names)]",
            Allow,
            30..60,
        ),
        (
            "#![forbid(clippy::negative_feature_names)]\n#![deny(clippy::negative_feature_names)]",
            Deny,
            51..81,
        ),
    ] {
        assert_eq!(
            decide(source.as_bytes()),
            Some(CrateLevel {
                decision: Decision::Level(level),
                selector: Some(selector),
                limit: None
            }),
            "{source}"
        );
    }
    for source in [
        "#![forbid(clippy::negative_feature_names)] #![deny(clippy::cargo)] #![allow(clippy::negative_feature_names)]",
        "#![forbid(clippy::cargo)] #![forbid(clippy::negative_feature_names)] #![allow(clippy::cargo)]",
    ] {
        assert_eq!(decide(source.as_bytes()), None, "{source}");
    }
}

/// A source group can restore a warning. A final allowance must identify the cap or the warnings group that supplied it.
/// Inferring the winner from the level alone can lose the source selector or name the wrong project setting.
#[test]
fn package_directives_keep_the_winning_limit() {
    use rsc_lint::clippy::{CrateLevel, Decision, LevelLimit, NEGATIVE_FEATURE_NAMES, RulePolicy};
    use rsc_syntax::{Edition::E2024, parse};
    let group = parse(b"#![warn(warnings)]", E2024);
    let rule = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Warn, Deny);
    assert_eq!(
        unconditional(&rule, &group),
        Some(CrateLevel {
            decision: Decision::Level(Warn),
            selector: Some(8..16),
            limit: None,
        })
    );
    let denial = parse(b"#![deny(clippy::cargo)]", E2024);
    let silent = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Allow, Allow);
    for (cap, limit) in [(Warn, LevelLimit::Warnings), (Allow, LevelLimit::Cap)] {
        assert_eq!(
            unconditional(&silent.clone().with_limits(cap, false), &denial),
            Some(CrateLevel {
                decision: Decision::Level(Allow),
                selector: Some(8..21),
                limit: Some(limit),
            })
        );
    }
}

/// A later level can settle both test and library builds. Stopping at the first unknown drops the final selector.
/// A conditional prohibition, expectation or crate gate can still change the result.
#[test]
fn package_directives_after_an_unknown_condition() {
    use rsc_lint::clippy::{CrateLevel, Decision, NEGATIVE_FEATURE_NAMES, RulePolicy};
    use rsc_syntax::{Edition::E2024, parse};
    let rule = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Warn, Warn);
    let decide = |bytes: &[u8]| unconditional(&rule, &parse(bytes, E2024));
    for (source, level, selector) in [
        (
            "#![cfg_attr(test, deny(warnings))]\n#![deny(clippy::cargo)]",
            Deny,
            43..56,
        ),
        (
            "#![cfg_attr(test, deny(clippy::cargo))]\n#![allow(clippy::cargo)]",
            Allow,
            49..62,
        ),
        ("#![cfg_attr(test, allow(warnings))]\n#![deny(warnings)]", Deny, 44..52),
    ] {
        assert_eq!(
            decide(source.as_bytes()),
            Some(CrateLevel {
                decision: Decision::Level(level),
                selector: Some(selector),
                limit: None
            }),
            "{source}"
        );
    }
    for source in [
        "#![cfg_attr(test, deny(warnings))] #![warn(clippy::cargo)]",
        "#![cfg_attr(test, forbid(warnings))] #![deny(clippy::cargo)]",
        "#![cfg_attr(test, forbid(clippy::cargo))] #![allow(clippy::cargo)]",
        "#![cfg_attr(test, expect(clippy::cargo))] #![deny(clippy::cargo)]",
        "#![cfg_attr(test, cfg(any()))] #![deny(clippy::cargo)]",
    ] {
        assert_eq!(decide(source.as_bytes()), None, "{source}");
    }
}

/// Clippy checks the manifest even for an empty crate. A false cfg discards only the directives that follow it.
#[test]
fn package_directives_before_crate_cfg() {
    use rsc_lint::clippy::{CrateLevel, CratePolicy, Decision, NEGATIVE_FEATURE_NAMES, RulePolicy};
    use rsc_syntax::{Edition::E2024, parse};
    let rule = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Warn, Warn);
    let level = |source: &str| {
        let tree = parse(source.as_bytes(), E2024);
        CratePolicy::read(&tree, 512, |predicate| match predicate {
            b"any()" => Some(false),
            b"all()" => Some(true),
            b"test" => None,
            _ => panic!("unexpected predicate {predicate:?}"),
        })
        .unwrap()
        .and_then(|policy| policy.level(&rule))
    };
    let project = Some(CrateLevel {
        limit: None,
        decision: Decision::Level(Warn),
        selector: None,
    });
    for source in [
        "#![cfg(any())] #![deny(warnings)]",
        "#![cfg_attr(all(), cfg(any()), allow(clippy::cargo))]",
        "#![cfg(test)] #![allow(clippy::complexity)]",
        "#![cfg_attr(test, cfg(all()))]",
    ] {
        assert_eq!(level(source), project, "{source}");
    }
    for source in [
        "#![allow(clippy::cargo)] #![cfg(any())] #![deny(clippy::cargo)]",
        "#![cfg_attr(all(), allow(clippy::cargo), cfg(any()))] #![deny(clippy::cargo)]",
        "#![cfg_attr(any(), cfg(any()))] #![allow(clippy::cargo)]",
        "#![allow(clippy::cargo)] #![cfg(test)]",
    ] {
        let start = source.find("clippy::cargo").unwrap();
        assert_eq!(
            level(source),
            Some(CrateLevel {
                limit: None,
                decision: Decision::Level(Allow),
                selector: Some(start..start + "clippy::cargo".len())
            }),
            "{source}"
        );
    }
    assert_eq!(level("#![cfg_attr(test, cfg(any()))] #![deny(warnings)]"), None);
}

/// The same root can be both a library and its test. Apply each nested condition only to its own targets.
#[test]
fn package_directives_per_target() {
    use rsc_lint::clippy::{
        CrateLevel, CratePolicy, Decision, NEGATIVE_FEATURE_NAMES, REDUNDANT_FEATURE_NAMES, RulePolicy,
    };
    use rsc_syntax::{Edition::E2024, parse};
    let source = "#![cfg_attr(test, cfg_attr(extra, deny(clippy::negative_feature_names)))]\n#![allow(clippy::redundant_feature_names)]";
    let tree = parse(source.as_bytes(), E2024);
    let negative = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Warn, Warn);
    let redundant = RulePolicy::new(REDUNDANT_FEATURE_NAMES, &["clippy::cargo"], Warn, Warn);
    let selected = |name: &str, level| {
        let start = source.find(name).unwrap();
        Some(CrateLevel {
            limit: None,
            decision: Decision::Level(level),
            selector: Some(start..start + name.len()),
        })
    };
    let unchanged = Some(CrateLevel {
        limit: None,
        decision: Decision::Level(Warn),
        selector: None,
    });
    for (test, extra, expected) in [
        (None, None, None),
        (None, Some(false), unchanged.clone()),
        (Some(false), None, unchanged),
        (Some(true), None, None),
        (Some(true), Some(true), selected(NEGATIVE_FEATURE_NAMES, Deny)),
    ] {
        let directives = CratePolicy::read(&tree, 512, |predicate| match predicate {
            b"test" => test,
            b"extra" if test != Some(false) => extra,
            _ => panic!("unexpected predicate {predicate:?}"),
        })
        .unwrap()
        .unwrap();
        assert_eq!(directives.level(&negative), expected);
        assert_eq!(directives.level(&redundant), selected(REDUNDANT_FEATURE_NAMES, Allow));
    }
}

/// Contract: a finding proves its edit only when the new code keeps the behavior. Each row has the replaced text, the
/// proposal of the driver and the text that a host can write without a review. No proposal removes a comment. Defect:
/// `--fix` removes a panic, a comment or a length check, it calls another method, or it runs a destructor later.
#[test]
fn proved_edits() {
    let get = [
        "trait Head { fn first(self) -> usize; } impl Head for &&[i32] { fn first(self) -> usize { 4 } }
        fn read(s: &&[i32]) { let _ = s.get(0); let s = *s; let _ = s.get(0); }",
        "type Pair=[i32;2];
        fn values(s:&[i32], t:&[i32], p:&Pair) {
            let _=s.get(s.len()-1);
            let _=s.get(t.len()-1);
            let _=s[1..].iter().next();
            let _=s[0..].iter().next();
            let _=p.get(0);
            let _=p.get(p.len()-1);
            let _=p.get(p.len() /* length */ -1);
            let _=p[1..].iter().next();
            let _=p[2..].iter().next();
            let _=p[3..].iter().next();
        }
        fn last(s:&[i32])->Option<&i32> { if s.is_empty() {return None;} s.get(s.len()-1) }
        fn second(s:&[i32])->Option<&i32> { if s.is_empty() {return None;} s[1..].iter().next() }
        fn hidden(s:&[i32])->Option<&i32> { if !s.is_empty() {return None;} s.get(s.len()-1) }
        fn again(s:&[i32], t:&[i32])->Option<i32> { if s.is_empty() {return None;} let s=t; s.get(s.len()-1).copied() }
        fn cleared(s:&mut Vec<i32>)->Option<&i32> { if s.is_empty() {return None;} s.clear(); s.get(s.len()-1) }
        trait Lookup {fn last(&self)->Option<&i32>;}
        impl Lookup for [u8;2] {fn last(&self)->Option<&i32>{None}}
        fn local(s:&[u8;2])->Option<&u8> {s.get(s.len()-1)}",
        "fn first(s:&mut [i32])->Option<&mut i32> {s[0..].iter_mut().next()}
        fn pair(s:&mut [i32;2])->Option<&mut i32> {s[1..].iter_mut().next()}
        fn unknown(s:&mut [i32])->Option<&mut i32> {s[1..].iter_mut().next()}
        fn guarded(s:&mut [i32])->Option<&mut i32> {if s.is_empty() {return None;} s[1..].iter_mut().next()}
        fn past(s:&mut [i32])->Option<&mut i32> {if s.is_empty() {return None;} s[2..].iter_mut().next()}
        fn empty(s:&mut [i32])->Option<&mut i32> {if !s.is_empty() {return None;} s[1..].iter_mut().next()}
        fn end<'a>(s:&'a mut [i32;1])->Option<&'a mut i32> {s[1..].iter_mut().next()}
        fn noted(s:&mut [i32;2])->Option<&mut i32> {s[1..].iter_mut() /* keep */.next()}",
        "struct Own([i32;2]);
        impl std::ops::Deref for Own { type Target=[i32]; fn deref(&self)->&[i32] {&self.0} }
        fn own(s:&Own, r:&std::rc::Rc<Vec<i32>>) { let _=s.get(0); let _=r.get(0); }
        struct Named([i32;2]); impl Named { fn first(&self)->Option<&i32> {self.0.last()} }
        impl std::ops::Deref for Named { type Target=[i32]; fn deref(&self)->&[i32] {&self.0} }
        fn named(n:&Named) { let _=n.get(0); }",
    ];
    let iterate = [
        "fn opaque(mut s: impl Iterator<Item = u8> + Clone) {
            let _ = s.nth(0);
            let _ = s.clone().nth(0);
            let _ = s.clone().filter(|&x| x > 0).next();
            let _ = s.skip(1).next();
        }
        fn text(s: &str, n: usize) {
            let _ = s.chars().nth(0);
            let _ = s.bytes().count();
            let _ = s.bytes().nth(n);
            let _ = s.as_bytes().len();
            let _ = s[..n].as_bytes();
            let _ = s.bytes(/* keep */).count();
        }",
        "fn items(a: &mut [i32], n: usize, t: &str) {
            let _ = a.iter_mut().count();
            let _ = a.iter_mut().nth(/* keep */n);
            let _ = a.iter() /* keep */ .nth(n);
            let _ = a.iter().skip(0).next();
            let _ = a.iter().filter(|&&x| x > 0).next();
            let _ = a.iter().filter(move |&&x| x > 0).next();
            let _ = a.iter().skip(t.bytes().count()).next();
        }",
    ];
    type Row = (&'static str, &'static str, &'static str, Option<&'static str>);
    let (first, last, next) = ("get_first", "get_last_with_len", "iter_next_slice");
    let same = |rule, text, edit| (rule, text, edit, Some(edit));
    let expected: [&[Row]; 6] = [
        &[
            (first, "s.get(0)", "s.first()", None),
            same(first, "s.get(0)", "s.first()"),
        ],
        &[
            (last, "s.get(s.len()-1)", "s.last()", None),
            (next, "s[1..].iter().next()", "s.get(1)", None),
            same(next, "s[0..].iter().next()", "s.first()"),
            same(first, "p.get(0)", "p.first()"),
            same(last, "p.get(p.len()-1)", "p.last()"),
            (last, "p.get(p.len() /* length */ -1)", "", None),
            same(next, "p[1..].iter().next()", "p.get(1)"),
            same(next, "p[2..].iter().next()", "p.get(2)"),
            (next, "p[3..].iter().next()", "p.get(3)", None),
            same(last, "s.get(s.len()-1)", "s.last()"),
            same(next, "s[1..].iter().next()", "s.get(1)"),
            (last, "s.get(s.len()-1)", "s.last()", None),
            (last, "s.get(s.len()-1)", "s.last()", None),
            (last, "s.get(s.len()-1)", "s.last()", None),
            (last, "s.get(s.len()-1)", "s.last()", None),
        ],
        &[
            same(next, "s[0..].iter_mut().next()", "s.first_mut()"),
            (next, "s[1..].iter_mut().next()", "s.get(1)", Some("s.get_mut(1)")),
            (next, "s[1..].iter_mut().next()", "s.get(1)", None),
            (next, "s[1..].iter_mut().next()", "s.get(1)", Some("s.get_mut(1)")),
            (next, "s[2..].iter_mut().next()", "s.get(2)", None),
            (next, "s[1..].iter_mut().next()", "s.get(1)", None),
            (next, "s[1..].iter_mut().next()", "s.get(1)", Some("s.get_mut(1)")),
            (next, "s[1..].iter_mut() /* keep */.next()", "", None),
        ],
        &[
            (first, "s.get(0)", "s.first()", None),
            same(first, "r.get(0)", "r.first()"),
            (first, "n.get(0)", "n.first()", None),
        ],
        &[
            ("iter_nth_zero", "s.nth(0)", "s.next()", None),
            ("iter_nth_zero", "s.clone().nth(0)", "s.clone().next()", None),
            (
                "filter_next",
                "s.clone().filter(|&x| x > 0).next()",
                "s.clone().find(|&x| x > 0)",
                None,
            ),
            ("iter_skip_next", ".skip(1).next()", ".nth(1)", None),
            same("iter_nth_zero", "s.chars().nth(0)", "s.chars().next()"),
            same("bytes_count_to_len", "s.bytes().count()", "s.len()"),
            same("bytes_nth", "s.bytes().nth(n)", "s.as_bytes().get(n).copied()"),
            same("needless_as_bytes", "s.as_bytes().len()", "s.len()"),
            (
                "sliced_string_as_bytes",
                "s[..n].as_bytes()",
                "&s.as_bytes()[..n]",
                None,
            ),
            ("bytes_count_to_len", "s.bytes(/* keep */).count()", "", None),
        ],
        &[
            same("iter_count", "a.iter_mut().count()", "a.len()"),
            same("iter_nth", "iter_mut().nth", "get_mut"),
            ("iter_nth", "a.iter() /* keep */ .nth(n)", "", None),
            same("iter_skip_next", ".skip(0).next()", ".nth(0)"),
            ("iter_skip_zero", "0", "1", None),
            same(
                "filter_next",
                "a.iter().filter(|&&x| x > 0).next()",
                "a.iter().find(|&&x| x > 0)",
            ),
            (
                "filter_next",
                "a.iter().filter(move |&&x| x > 0).next()",
                "a.iter().find(move |&&x| x > 0)",
                None,
            ),
            same(
                "iter_skip_next",
                ".skip(t.bytes().count()).next()",
                ".nth(t.bytes().count())",
            ),
            same("bytes_count_to_len", "t.bytes().count()", "t.len()"),
        ],
    ];
    let rules: std::collections::BTreeSet<_> = expected.iter().copied().flatten().map(|row| row.0).collect();
    let selected = |rule: &str| rules.contains(rule.trim_start_matches("clippy::"));
    for edition in [rsc_syntax::Edition::E2021, rsc_syntax::Edition::E2024] {
        for (source, expected) in get.iter().chain(&iterate).zip(expected) {
            let mut got = Vec::new();
            with_checked(&Case::new(source, edition), selected, |hit| {
                let (rule, proved, correction) = (hit.rule, hit.proved, hit.correction.clone());
                let whole = hit.range.clone();
                let (range, _, text) = hit.edits().pop().unwrap_or((whole, "", String::new()));
                let written = proved.then(|| correction.unwrap_or_else(|| text.clone()));
                got.push((rule, source.get(range).unwrap(), text, written));
            });
            let rows = got.iter().map(|(rule, old, new, written)| {
                (rule.trim_start_matches("clippy::"), *old, &**new, written.as_deref())
            });
            for (got, expected) in rows.zip(expected) {
                assert_eq!(got, *expected, "{edition:?}");
            }
            assert_eq!(got.len(), expected.len());
        }
    }
}

/// Contract: a finding proves its edit only when no part that the check cannot read can give the method. Each line hides
/// a trait with a method `first`, or can hide one. The own method of a `&[T]` wins over each trait. A part that can bind
/// the name `Vec` leaves the first call without a finding. Defect: `--fix` calls the method of another trait or type, and
/// the code still compiles.
#[test]
fn unread_parts_prove_no_edit() {
    let calls = "fn read(v: &Vec<i32>, s: &[i32]) { let _ = (v.get(0), s.get(0)); }";
    for (line, proved) in [
        ("#[derive(ext::Pick)] struct S;", &[true, true][..]),
        ("thread_local! { static A: u8 = const { 0 }; }", &[true, true]),
        ("use ext::Pick;", &[false, true]),
        ("use ext::Pick as _;", &[false, true]),
        ("use ext::*;", &[true]),
        ("#[cfg(set)] use std::collections::VecDeque as Vec;", &[true]),
        ("#[cfg(set)] struct Vec<T>(T);", &[true]),
        ("#[cfg(set)] ext::pick! {}", &[true]),
        ("ext::pick! { Vec<i32> }", &[false, true]),
        ("#[ext::pick] impl S {} struct S;", &[false, true]),
        ("mod pick;", &[false, true]),
        ("include!(\"pick.rs\");", &[false, true]),
        ("#[cfg(set)] mod pick { use super::*; }", &[false, true]),
        (
            "trait Pick { fn first(&self); } #[cfg(set)] impl Pick for Vec<i32> { fn first(&self) {} }",
            &[false, true],
        ),
    ] {
        let mut got = Vec::new();
        let cfg = |name: &str, _: Option<&str>| (name != "set").then_some(false);
        let source = format!("{line}\n{calls}");
        let case = Case {
            cfg: &cfg,
            ..Case::new(&source, rsc_syntax::Edition::E2024)
        };
        with_checked(&case, |rule| rule == "clippy::get_first", |hit| got.push(hit.proved));
        assert_eq!(got, proved, "{line}");
    }
}

/// Contract: the check of a test harness has the findings of its `#[test]` functions, and the check of a build has none.
/// Defect: a host proves no edit in a test, or it reports code that the build removes.
#[test]
fn test_functions_count_in_a_harness() {
    let source = "#[test] fn read() { let v = vec![1]; let _ = v.get(0); }";
    for harness in [false, true] {
        let mut got = Vec::new();
        let cfg = |name: &str, _: Option<&str>| Some(harness && name == "test");
        let case = Case {
            cfg: &cfg,
            ..Case::new(source, rsc_syntax::Edition::E2024)
        };
        with_checked(
            &case,
            |rule| rule == "clippy::get_first",
            |hit| {
                got.push(hit.edits().pop().map(|edit| edit.2));
            },
        );
        assert_eq!(got, vec![Some("v.first()".to_owned()); usize::from(harness)]);
    }
}

/// A literal false alternative cannot keep code in a test build. A raw flag named false can.
#[test]
fn exclusion_with_literal_predicates() {
    use rsc_lint::clippy::AttributeChecks;
    let src = "#[cfg(any(not(test), false))] fn a(){} #[cfg(any(not(test), r#false))] fn b(){} #[cfg(not(all(test, true)))] fn c(){}";
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2024);
    let checks = AttributeChecks::new(|name| name == "clippy::cfg_not_test");
    let (_, reports) = checks.check(&tree, 4096, (1, 102), |_| true).expect("valid predicates");
    let attrs = reports
        .iter()
        .map(|m| src.get(m.range.clone()).expect("attribute boundaries"))
        .collect::<Vec<_>>();
    assert_eq!(attrs, ["#[cfg(any(not(test), false))]", "#[cfg(not(all(test, true)))]"]);
}

/// The pinned rules skip an inner `cfg_attr(rustfmt, ..)`, `allow(unused_imports)` on a `#[macro_use]` crate and a
/// `use` of a `macro_rules!` macro. Before, each gave a native finding (corpus run 64: lexical-core, addr2line,
/// arrow-arith). One control for each rule keeps its finding.
#[test]
fn pinned_import_and_attribute_exceptions() {
    use rsc_lint::clippy::{AttributeChecks, NumericOptions, SourceChecks};
    let src = "#![cfg_attr(rustfmt, rustfmt_skip)]\n#[cfg_attr(rustfmt, rustfmt_skip)]\nfn f() {}\nmacro_rules! m { () => {} }\npub(crate) use m;\nuse core;\n#[allow(unused_imports)]\n#[macro_use]\nextern crate alloc;\n#[allow(unused_imports)]\nextern crate std;\n";
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2021);
    let mut hits = AttributeChecks::new(|_| true)
        .check(&tree, 4096, (1, 102), |_| true)
        .expect("valid attributes")
        .1;
    let mut checks = SourceChecks::new(NumericOptions::default(), false, "");
    for node in tree.root().descendants() {
        checks.visit(node, |_, _| true, |hit| hits.push(hit));
    }
    let mut rows: Vec<_> = hits
        .iter()
        .filter(|m| {
            matches!(
                m.rule,
                "clippy::deprecated_cfg_attr" | "clippy::useless_attribute" | "clippy::single_component_path_imports"
            )
        })
        .map(|m| {
            (
                m.rule,
                src.get(..m.range.start).unwrap_or_default().matches('\n').count() + 1,
            )
        })
        .collect();
    rows.sort_unstable();
    assert_eq!(
        rows,
        [
            ("clippy::deprecated_cfg_attr", 2),
            ("clippy::single_component_path_imports", 6),
            ("clippy::useless_attribute", 10),
        ]
    );
}
