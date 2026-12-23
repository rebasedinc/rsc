//! Literal Clippy comparisons through the candidate predicates.

use rsc_lint::{
    Level::{Allow, Deny, Warn},
    clippy::{NumericOptions, feature_names},
};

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

/// A list replaces the default names unless it contains the extension marker.
/// Clippy checks authored macro arguments. Using a normalized name would also flag raw identifiers and names from expansions.
#[test]
fn binding_names() {
    use rsc_lint::clippy::disallowed_name;
    let mut names = std::collections::BTreeSet::from(["probe", "β"]);
    assert_eq!(
        disallowed_name("foo", false, None).unwrap().to_string(),
        "use of a disallowed/placeholder name `foo`"
    );
    assert!(disallowed_name("foo", true, None).is_none());
    assert!(disallowed_name("foo", false, Some(&names)).is_none());
    assert!(disallowed_name("β", false, Some(&names)).is_some());
    names.insert("..");
    assert!(disallowed_name("quux", false, Some(&names)).is_some());
    assert!(disallowed_name("probe", false, Some(&names)).is_some());
    assert!(disallowed_name("bar", false, Some(&names)).is_none());
    names.insert("r#baz");
    assert!(disallowed_name("r#baz", false, Some(&names)).is_none());
}

/// The integer width controls a mask. Reversing the operands can change a no-op into a real calculation.
/// A signed remainder comparison must also work at the minimum integer.
#[test]
fn integer_operations() {
    use rsc_lint::clippy::identity_op;
    let tree = rsc_syntax::parse(
        b"fn f(){ x & y; x << y; x >> y; x - y; x % y; }",
        rsc_syntax::Edition::E2024,
    );
    let [mask, left, right, sub, rem] = tree.root().operators().collect::<Vec<_>>().try_into().unwrap();
    assert_eq!(
        identity_op(mask.into(), None, Some(255u8)),
        Some(rsc_lint::clippy::RetainedOperand::Left)
    );
    assert!(identity_op(mask.into(), None, Some(255u16)).is_none());
    assert!(identity_op(mask.into(), Some(-1i32), None).is_some());
    assert!(identity_op(left.into(), Some(1), Some(0)).is_none());
    assert!(identity_op(left.into(), None, Some(0)).is_some());
    assert!(identity_op(right.into(), Some(1), Some(0)).is_some());
    assert!(identity_op(sub.into(), None, Some(0)).is_some());
    assert!(identity_op(sub.into(), Some(0), None).is_none());
    assert!(identity_op(rem.into(), Some(i128::MAX), Some(i128::MIN)).is_some());
    assert!(identity_op(rem.into(), Some(i128::MIN), Some(i128::MAX)).is_none());
    assert!(identity_op(rem.into(), Some(-1), Some(-3)).is_some());
    assert!(identity_op(rem.into(), Some(0u128), Some(0u128)).is_none());
}

/// A scope must end at its owner. The latest rule or group on that owner wins.
/// An expectation must keep its original span after a UTF-8 edit and undo.
#[test]
fn scoped_policy() {
    use rsc_lint::clippy::{Decision, IDENTITY_OP, SourcePolicy};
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

/// A private package can opt into metadata checks. A license file and a nonempty keyword each satisfy one field.
/// Include siblings in Cargo order. A repeated key must keep each distinct affix exactly once.
#[test]
fn publication_policy() {
    let package = rsc_lint::clippy::PackageMetadata {
        name: "api",
        publish: false,
        description: "d",
        license: "",
        license_file: "LICENSE",
        repository: "repo",
        keywords: &["", "api"],
        categories: &[""],
    };
    assert_eq!(package.missing(false).count(), 0);
    assert_eq!(
        package.missing(true).next().unwrap().to_string(),
        "package `api` is missing `package.categories` metadata"
    );
    let public = rsc_lint::clippy::PackageMetadata {
        name: "core",
        publish: true,
        license_file: "",
        ..package
    };
    let members = [
        (package, &["with-x-support"][..]),
        (public, &["no-std", "with-x-support"][..]),
    ];
    let rules = rsc_lint::clippy::CargoPolicy {
        metadata: Warn,
        negative: Deny,
        redundant: Warn,
        ignore_publish: false,
    };
    let mut reports = Vec::new();
    rules.check(&members, |rule, level, message| {
        reports.push((rule, level, message.to_string()))
    });
    let metadata = "clippy::cargo_common_metadata";
    let redundant = "clippy::redundant_feature_names";
    assert_eq!(
        reports,
        [
            (
                metadata,
                Warn,
                "package `core` is missing `either package.license or package.license_file` metadata".into()
            ),
            (
                metadata,
                Warn,
                "package `core` is missing `package.categories` metadata".into()
            ),
            (
                redundant,
                Warn,
                r#"the "with-" prefix in the feature name "with-x-support" is redundant"#.into()
            ),
            (
                redundant,
                Warn,
                r#"the "-support" suffix in the feature name "with-x-support" is redundant"#.into()
            ),
            (
                "clippy::negative_feature_names",
                Deny,
                r#"the "no-" prefix in the feature name "no-std" is negative"#.into()
            ),
        ]
    );
}

/// A match arm can end without a comma. An explicit marker covers one field or argument.
/// A nested override must not outlive its statement or hide the following arm.
#[test]
fn member_policy() {
    use rsc_lint::clippy::{Decision, IDENTITY_OP, SourcePolicy};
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
    use rsc_lint::clippy::{
        DISALLOWED_NAMES, Decision, EQ_OP, IDENTITY_OP, SourcePolicy, disallowed_name, eq_op, identity_op,
    };
    let src = include_str!("fixtures/stock/suppressions.rs");
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2021);
    let policy = SourcePolicy::read(&tree, 4096, |_| false).unwrap();
    let name = "configuration_probe";
    let config = std::collections::BTreeSet::from([name]);
    assert!(disallowed_name(name, false, None).is_none());
    assert!(disallowed_name(name, false, Some(&config)).is_some());
    let at = src.find("configuration_probe: i32").unwrap();
    assert_eq!(policy.at(at, DISALLOWED_NAMES, &[], Deny), Some(Decision::Level(Deny)));
    let compare = tree.root().operators().find(|op| op.text() == b"==").unwrap();
    assert_eq!(
        policy.at(compare.range().start, EQ_OP, &[], Deny),
        Some(Decision::Level(Deny))
    );
    assert_eq!(
        eq_op(compare.into(), Some(at), Some(at)).unwrap().to_string(),
        "equal expressions as operands to `==`"
    );
    assert!(eq_op(compare.into(), Some(at), Some(at + 1)).is_none());
    assert!(eq_op::<usize>(compare.into(), None, None).is_none());
    let plus = tree.root().operators().find(|op| op.text() == b"+").unwrap();
    assert!(eq_op(plus.into(), Some(at), Some(at)).is_none());
    assert_eq!(plus.range().start, src.find("+ 0").unwrap());
    assert_eq!(
        policy.at(plus.range().start, IDENTITY_OP, &[], Deny),
        Some(Decision::Level(Deny))
    );
    assert_eq!(
        identity_op(plus.into(), None, Some(0i32)).unwrap().to_string(),
        "this operation has no effect"
    );
}

#[path = "clippy/cargo.rs"]
mod cargo;
#[path = "clippy/config.rs"]
mod config;

#[path = "clippy/expansion.rs"]
mod expansion;

#[path = "fixtures/packages.rs"]
mod packages;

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

/// A finding, whether an included file holds it, and its other locations.
type Located = (spelling::Finding, (bool, Vec<std::ops::Range<usize>>));

/// Compare two lists of findings by place, rule and message. A native group can report its rules in another order than
/// the driver.
fn same(mut actual: Vec<Located>, mut expected: Vec<Located>, label: &str) {
    for rows in [&mut actual, &mut expected] {
        rows.sort_by(|(a, _), (b, _)| {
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
    let src = b"#![cfg_attr(miri, allow(dead_code))]\n#![cfg_attr(unix, allow(dead_code))]\nfn f() -> S {\n    S {\n        #[allow(deprecated)]\n        a: g(),\n        #[allow(deprecated)]\n        b: g(),\n    }\n}\n#[warn(unused)]\n#[warn(unused)]\nfn h() {}\n";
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
    use methods::span;
    use rsc_analysis::{Analysis, Input};
    use rsc_lint::clippy::{Decision, SourcePolicy, element_access, iterator_call};

    let tree = rsc_syntax::parse(methods::SOURCE.as_bytes(), edition);
    let input = Input {
        unit: b"access",
        context: b"pinned",
        tree: &tree,
    };
    let analysis = Analysis::new(input).expect("complete method fixture");
    let resolved = analysis.methods(input).expect("same input revision");
    let source = SourcePolicy::read(&tree, 4096, |_| false).expect("fixture policy");
    let mut got = Vec::new();
    let mut suppressed = Vec::new();
    for node in tree.root().descendants() {
        let finding = if let Some(hit) = element_access(node, resolved).expect("element access facts") {
            spelling::Finding {
                rule: hit.rule,
                message: hit.to_string(),
                edits: hit
                    .suggestion()
                    .into_iter()
                    .map(|edit| (node.range(), "MachineApplicable", edit))
                    .collect(),
                range: node.range(),
                advice: None,
                related: None,
            }
        } else if let Some(hit) = iterator_call(node, resolved).expect("sequence operation facts") {
            spelling::Finding {
                rule: hit.rule,
                message: hit.message.to_owned(),
                edits: hit.suggestion.into_iter().collect(),
                range: hit.range,
                advice: None,
                related: hit.related,
            }
        } else {
            continue;
        };
        let entry = rsc_lint::catalog::clippy(finding.rule).expect("pinned method rule");
        let level = source
            .at(finding.range.start, entry.name, entry.groups, Warn)
            .expect("effective level");
        if level != Decision::Level(Warn) {
            suppressed.push((finding.range, level));
        } else {
            got.push(finding);
        }
    }
    assert_eq!(
        suppressed,
        [
            (span(146, "s.get(0)"), Decision::Level(Allow)),
            (
                span(149, "s.get(0)"),
                Decision::Expect(span(148, "#[expect(clippy::get_first)]"))
            ),
        ]
    );
    let function = tree.root().child_nodes().last().expect("operand fixture");
    compare_operands(function, &mut got);
    assert_eq!(got, methods::expected(true));
}

// These are the resolved inputs for the last function only. Each parameter has one binding and no shadow.
// x, y and foo are u32. a and b are f32. All three casts have a four-byte alignment.
fn compare_operands(function: rsc_syntax::SyntaxNode<'_>, out: &mut Vec<spelling::Finding>) {
    use rsc_lint::clippy::{
        BinaryOperator, DISALLOWED_NAMES, EQ_OP,
        IntegerOperand::{Literal, Other},
        PrimitiveOrder::{Float, Total},
        casts, disallowed_name, eq_op, expressions,
    };
    use rsc_syntax::{NodeKind as N, SyntaxNode};
    let mut emit = |node: SyntaxNode<'_>, rule, message| {
        out.push(spelling::Finding {
            rule,
            range: node.range(),
            message,
            edits: vec![],
            advice: None,
            related: None,
        })
    };
    let names = std::collections::BTreeSet::from(["configuration_probe"]);
    for param in function.child_nodes().filter(|n| n.kind() == N::Parameter) {
        let name = param.child_nodes().next().expect("parameter pattern");
        if let Some(hit) = disallowed_name(
            str::from_utf8(name.text()).expect("parameter name"),
            false,
            Some(&names),
        ) {
            emit(name, DISALLOWED_NAMES, hit.to_string());
        }
    }
    let mut expressions = function
        .descendants()
        .filter(|n| n.kind() == N::Statement)
        .flat_map(|n| n.child_nodes().filter(|c| c.kind() == N::Binary));
    let mut next = || expressions.next().expect("binary expression in the operand fixture");
    fn parts(node: SyntaxNode<'_>) -> [SyntaxNode<'_>; 3] {
        let mut children = node.child_nodes();
        let parts = std::array::from_fn(|_| children.next().expect("operand or operator"));
        assert!(children.next().is_none());
        parts
    }
    fn op(node: SyntaxNode<'_>) -> BinaryOperator<'_> {
        BinaryOperator {
            text: node.text(),
            expanded: false,
        }
    }
    for keys in [[1, 1], [1, 2]] {
        let node = next();
        if let Some(hit) = eq_op(op(parts(node)[1]), Some(keys[0]), Some(keys[1])) {
            emit(node, EQ_OP, hit.to_string());
        }
    }
    for (left, right) in [
        (Other, Literal(0u32)),
        (Literal(0), Other),
        (Other, Literal(1)),
        (Literal(0), Other),
        (Other, Literal(1)),
        (Other, Literal(2)),
    ] {
        let node = next();
        out.extend(expressions::integer(node, left, right).into_iter().map(source_finding));
    }
    assert_eq!(next().text(), b"a / b");
    for (order, rhs) in [(Total, 2), (Float, 2), (Total, 3)] {
        let node = next();
        out.extend(expressions::comparisons(node, order, [1, 2], [1, rhs]).map(source_finding));
    }
    let alignment = std::num::NonZeroU64::new(4).expect("u32 alignment");
    for address in [1, 4, 5] {
        out.extend(casts::dangling(next(), address, alignment).map(source_finding));
    }
    assert!(expressions.next().is_none());
}

/// A closer trait can redirect only the replacement. Keep the original warning and refuse the edit.
/// A shadowed binding leaves the next call incomplete even when its bytes are identical.
#[test]
fn first_replacement() {
    use rsc_analysis::{Analysis, Input};
    use rsc_lint::clippy::get_first;
    let tree = rsc_syntax::parse(
        b"
trait Head { fn first(self) -> usize; }
impl Head for &&[i32] { fn first(self) -> usize { 4 } }
fn read(s: &&[i32]) {
    let _ = s.get(0);
    let s = *s;
    let _ = s.get(0);
}
",
        rsc_syntax::Edition::E2024,
    );
    let input = Input {
        unit: b"access",
        context: b"pinned",
        tree: &tree,
    };
    let analysis = Analysis::new(input).unwrap();
    let methods = analysis.methods(input).unwrap();
    let mut calls = tree.root().descendants().filter(|n| n.method_receiver().is_some());
    let hit = get_first(calls.next().unwrap(), methods).unwrap().unwrap();
    assert_eq!(hit.to_string(), "accessing first element with `s.get(0)`");
    assert_eq!(hit.suggestion(), None);
    let next = calls.next().unwrap();
    assert_eq!(get_first(next, methods).unwrap_err(), next.range());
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
        for lit in tree.root().literals() {
            rsc_lint::clippy::numeric_literal(lit, options, |m| {
                let mut edits = m.suggestions();
                let (mode, replacement) = edits.next().unwrap();
                assert_eq!(mode, "MaybeIncorrect");
                assert_eq!(edits.next(), None);
                found.push((str::from_utf8(lit.text()).unwrap(), m.rule, replacement));
            });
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

/// The numerator alone can erase division. A reference excludes plain integer division.
/// A constant expression equal to one does not have the same remainder diagnostic as a literal.
#[test]
fn arithmetic_forms() {
    use rsc_lint::clippy::{
        IntegerOperand::{Constant, Literal, Negated, Other, Reference},
        integer_checks,
    };
    let tree = rsc_syntax::parse(b"fn f(){ x / y; x % y; x & y; }", rsc_syntax::Edition::E2024);
    let [div, rem, and] = tree.root().operators().collect::<Vec<_>>().try_into().unwrap();
    let checks = |op: rsc_syntax::SyntaxOperator<'_>, l, r| {
        integer_checks(op.into(), l, r)
            .map(|(rule, _)| rule)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        checks(div, Literal(0), Other),
        ["clippy::erasing_op", "clippy::integer_division"]
    );
    assert_eq!(checks(div, Other, Literal(0)), ["clippy::integer_division"]);
    assert_eq!(checks(div, Constant(0), Reference), ["clippy::erasing_op"]);
    assert_eq!(checks(and, Other, Constant(0)), ["clippy::erasing_op"]);
    assert_eq!(checks(rem, Other, Literal(1)), ["clippy::modulo_one"]);
    assert_eq!(checks(rem, Other, Negated(-1)), ["clippy::modulo_one"]);
    assert!(checks(rem, Other, Constant(1)).is_empty());
}

/// A child can override a rule without resetting the parent's warnings group.
/// Applying the group at the declaration loses the original rule and can assign an expectation to the wrong file.
#[test]
fn external_levels() {
    use rsc_lint::clippy::{Decision, IDENTITY_OP, RulePolicy, SourcePolicy};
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
    use rsc_lint::clippy::{Decision, IDENTITY_OP, RulePolicy, SourcePolicy};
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
    use rsc_lint::clippy::{Decision, IDENTITY_OP, RulePolicy, SourcePolicy};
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

/// A macro argument can survive as a literal expression. A partial suffix or digits in a string must never supply an edit.
#[test]
fn numeric_arguments() {
    use rsc_lint::clippy::numeric_token;
    let src = r#"fn f() { let _ = vec![0u8; 4]; let _ = "0u8"; }"#;
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2024);
    let start = src.find("0u8").unwrap();
    let quoted = src.rfind("0u8").unwrap();
    let mut found = Vec::new();
    let mut check = |range| {
        numeric_token(&tree, range, false, NumericOptions::default(), |m| {
            found.push((m.rule, m.suggestions().next()))
        })
    };
    check(start..start + 3).unwrap();
    for site in [
        start..start + 1,
        start..start + 4,
        quoted..quoted + 3,
        src.len()..usize::MAX,
    ] {
        assert_eq!(check(site.clone()), Err(site));
    }
    assert_eq!(
        found,
        [(
            "clippy::unseparated_literal_suffix",
            Some(("MachineApplicable", "0_u8".into()))
        )]
    );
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

/// Macro arguments can contain active operators without grammatical operator nodes.
/// A left identity keeps the right spelling even when both operands have the identity value.
#[test]
fn expanded_operators() {
    use rsc_lint::clippy::{
        BinaryOperator, IntegerOperand::*, RetainedOperand::Right, eq_op, identity_op, integer_checks,
    };
    let source = b"fn f() { consume!(0 + 0u32, 0 / n); }";
    let tree = rsc_syntax::parse(source, rsc_syntax::Edition::E2024);
    let plus = BinaryOperator {
        text: &tree.source()[20..21],
        expanded: false,
    };
    assert_eq!(identity_op(plus, Some(0u32), Some(0)), Some(Right));
    assert_eq!(
        identity_op(BinaryOperator { expanded: true, ..plus }, None, Some(0u32)),
        None
    );
    let div = BinaryOperator {
        text: &tree.source()[30..31],
        expanded: true,
    };
    assert!(
        eq_op(
            BinaryOperator {
                text: b"==",
                expanded: true
            },
            Some(1),
            Some(1)
        )
        .is_none()
    );
    assert_eq!(
        integer_checks(div, Literal(0usize), Other).collect::<Vec<_>>(),
        [("clippy::integer_division", "integer division")]
    );
}

/// An active macro argument retains both authored findings. A quoted copy must never offer an edit.
#[test]
fn attribute_arguments() {
    use rsc_lint::clippy::attribute_argument;
    let src = br##"select!{#[allow(dead_code)] fn f() {}} const S: &str = "#[allow(dead_code)]";"##;
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2024);
    let got = attribute_argument(&tree, 8..27, 10..15, false)
        .unwrap()
        .map(|m| (m.rule, m.suggestion(), m.range))
        .collect::<Vec<_>>();
    assert_eq!(
        got,
        [
            (
                "clippy::allow_attributes",
                Some(("MachineApplicable", "expect")),
                10..15
            ),
            ("clippy::allow_attributes_without_reason", None, 8..27),
        ]
    );
    let quoted = src.len() - 21;
    let range = quoted..quoted + 19;
    assert_eq!(
        attribute_argument(&tree, range.clone(), quoted + 2..quoted + 7, false).err(),
        Some(range)
    );
}

/// Clippy skips grouping checks in a local expansion. The same token can still require a suffix edit.
#[test]
fn expanded_numbers() {
    use rsc_lint::clippy::numeric_token;
    let src = b"macro_rules! n { () => { 123456u32 } }";
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2024);
    let mut found = Vec::new();
    numeric_token(&tree, 25..34, true, NumericOptions::default(), |m| found.push(m.rule)).unwrap();
    assert_eq!(found, ["clippy::unseparated_literal_suffix"]);
}

/// An assertion can compare a named constant with its value. Unknown arguments must never match each other.
#[test]
fn assertion_constants() {
    use rsc_lint::clippy::eq_assertion;
    let radix = f64::RADIX;
    assert_eq!(
        eq_assertion("assert_eq", Some(radix), Some(2)).unwrap().to_string(),
        "identical args used in this `assert_eq!` macro call"
    );
    assert!(eq_assertion("assert_ne", Some(radix), Some(3)).is_none());
    assert!(eq_assertion::<u32>("debug_assert_eq", None, None).is_none());
    assert!(eq_assertion("matches", Some(2), Some(2)).is_none());
}

/// An unknown Clippy name must not silence an unrelated warning or lower a denied warning.
#[test]
fn warnings_keep_their_namespace() {
    use rsc_lint::clippy::{Decision, IDENTITY_OP, SourcePolicy};
    use rsc_syntax::{Edition::E2024, parse};

    let source = b"#![deny(warnings)] #[allow(clippy::warnings)] fn f(x:i32)->i32{x+0}";
    let tree = parse(source, E2024);
    let policy = SourcePolicy::read(&tree, 1000, |_| false).unwrap();
    let op = source.iter().position(|&byte| byte == b'+').unwrap();
    assert_eq!(policy.at(op, IDENTITY_OP, &[], Warn), Some(Decision::Level(Deny)));
}

/// Expansion removes `#[derive(..)]` before the driver reads the gap after a doc comment. The gap then holds the text
/// of the derive, so the driver reports nothing (corpus run 74: convert_case, slotmap, tokio-stream, 12 findings).
/// The driver checks no item of an `extern` block. The control with `#[inline]` keeps its finding.
#[test]
fn derive_after_doc_gap() {
    use rsc_lint::clippy::{NumericOptions, SourceChecks};
    let src = "/// Derived.\n\n#[derive(Debug)]\npub struct Derived;\n/// Inline.\n\n#[inline]\npub fn inline() {}\nunsafe extern \"C\" {\n    /// Foreign.\n\n    fn foreign();\n}\n";
    let tree = rsc_syntax::parse(src.as_bytes(), rsc_syntax::Edition::E2021);
    let mut checks = SourceChecks::new(NumericOptions::default(), false, "")
        .select(|rule| rule == "clippy::empty_line_after_doc_comments");
    let mut lines = Vec::new();
    for node in tree.root().descendants() {
        checks.visit(
            node,
            |_, _| true,
            |hit| lines.push(src.get(..hit.range.start).unwrap_or_default().matches('\n').count() + 1),
        );
    }
    assert_eq!(lines, [5]);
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

/// Disabling a driver rule can leave a group diagnostic or break a warning expectation.
/// A forced warning and a project prohibition survive even without source directives.
/// Removing the first warning can move the location of a group denial to an unrelated diagnostic.
#[test]
fn driver_suppression() {
    use rsc_lint::{
        Level::Forbid,
        clippy::{IDENTITY_OP, RulePolicy, SourcePolicy},
    };
    use rsc_syntax::{Edition::E2024, parse};

    let blocked = |rule: &RulePolicy<'_>, src: &[u8]| {
        let tree = parse(src, E2024);
        let file = SourcePolicy::read(&tree, 1000, |_| false).unwrap();
        rule.blocks_suppression(&file)
    };
    let policy = |level| RulePolicy::new(IDENTITY_OP, &["clippy::complexity"], level, Warn);
    let quiet = b"#[allow(clippy::identity_op)] #[warn(clippy::style)] fn f() {}";
    assert!(!blocked(&policy(Deny), quiet));
    assert!(blocked(&policy(Forbid), quiet));
    assert!(blocked(&policy(Warn).with_limits(Allow, true), quiet));
    assert!(blocked(&policy(Allow), b"#![warn(clippy::complexity)]"));
    assert!(blocked(&policy(Warn), b"#[expect(warnings)] fn g() {}"));
    assert!(blocked(&policy(Deny), b"#[expect(clippy::identity_op)] fn h() {}"));
    assert!(blocked(&policy(Warn), b"#![deny(warnings)]"));
    assert!(blocked(&policy(Warn), b"#![forbid(warnings)]"));
    assert!(!blocked(&policy(Allow), b"#![deny(warnings)]"));
    assert!(!blocked(&policy(Warn), b"#![allow(warnings)]"));
}

/// A comparison with NaN can be neither less nor greater. Replacing the pair with inequality changes its result.
/// A second comparison that reads another binding cannot share the first pair.
#[test]
fn unordered_comparisons() {
    use rsc_lint::clippy::{
        PrimitiveOrder::{Float, Total},
        double_comparisons,
    };
    let tree = rsc_syntax::parse(b"fn f(){ a < b || a > b; a == b; }", rsc_syntax::Edition::E2024);
    let [lt, or, gt, eq] = tree
        .root()
        .operators()
        .map(Into::into)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let pair = [1, 2];
    assert_eq!(double_comparisons(Float, or, (lt, pair), (gt, pair)), None);
    assert_eq!(double_comparisons(Total, or, (lt, pair), (gt, pair)), Some("!="));
    assert_eq!(double_comparisons(Float, or, (eq, pair), (gt, pair)), Some(">="));
    assert_eq!(double_comparisons(Total, or, (eq, pair), (gt, [1, 3])), None);
}

/// A pointer replacement must preserve the address, including an address below the alignment of its target.
#[test]
fn pointer_address() {
    use rsc_lint::clippy::manual_dangling_ptr;
    let align = std::num::NonZeroU64::new(4);
    assert_eq!(manual_dangling_ptr(1, align, false), None);
    assert_eq!(manual_dangling_ptr(4, align, false), Some("dangling"));
    assert_eq!(manual_dangling_ptr(4, align, true), Some("dangling_mut"));
    assert_eq!(manual_dangling_ptr(4, None, true), None);
}

/// A build-free comparison cannot assume a crate condition or let the first item silence the whole crate.
#[test]
fn package_directives_without_build() {
    use rsc_lint::clippy::{CrateLevel, Decision, LevelLimit, NEGATIVE_FEATURE_NAMES, RulePolicy};
    use rsc_syntax::{Edition::E2024, parse};
    let rule = RulePolicy::new(NEGATIVE_FEATURE_NAMES, &["clippy::cargo"], Allow, Deny);
    let decide = |bytes: &[u8]| rule.unconditional_crate_level(&parse(bytes, E2024), 512).unwrap();
    // The cap changes the result. Clients still need the source that requested a denial.
    let case = parse(b"#![deny(clippy::cargo)]", E2024);
    assert_eq!(
        rule.clone()
            .with_limits(Warn, false)
            .unconditional_crate_level(&case, 512)
            .unwrap(),
        Some(CrateLevel {
            limit: Some(LevelLimit::Cap),
            decision: Decision::Level(Warn),
            selector: Some(8..21),
        })
    );
    // Unknown test mode changes a normal rule. It cannot silence a forced warning.
    let conditional = parse(b"#![cfg_attr(test, allow(clippy::cargo))]", E2024);
    assert_eq!(
        rule.clone()
            .with_limits(Allow, true)
            .unconditional_crate_level(&conditional, 512)
            .unwrap(),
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
    let decide = |bytes: &[u8]| rule.unconditional_crate_level(&parse(bytes, E2024), 512).unwrap();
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
        rule.unconditional_crate_level(&group, 512).unwrap(),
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
            silent
                .clone()
                .with_limits(cap, false)
                .unconditional_crate_level(&denial, 512)
                .unwrap(),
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
    let decide = |bytes: &[u8]| rule.unconditional_crate_level(&parse(bytes, E2024), 512).unwrap();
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

/// Bounds and dispatch change the safety of the same spelling. Do not remove a panic, change a binding,
/// drop a comment or redirect an array method to a trait. Preserve the neighboring safe edits.
#[test]
fn checked_element_changes() {
    use rsc_analysis::{Analysis, Input};
    use rsc_lint::clippy::{GET_FIRST, GET_LAST_WITH_LEN as LAST, ITER_NEXT_SLICE as NEXT, element_access};
    let source = br"
type Pair=[i32;2];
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
trait Lookup {fn last(&self)->Option<&i32>;}
impl Lookup for [u8;2] {fn last(&self)->Option<&i32>{None}}
fn local(s:&[u8;2])->Option<&u8> {s.get(s.len()-1)}
mod exclusive {
    pub fn first(s:&mut [i32])->Option<&mut i32> {s[0..].iter_mut().next()}
    pub fn pair(s:&mut [i32;2])->Option<&mut i32> {s[1..].iter_mut().next()}
    pub fn unknown(s:&mut [i32])->Option<&mut i32> {s[1..].iter_mut().next()}
    pub fn guarded(s:&mut [i32])->Option<&mut i32> {if s.is_empty() {return None;} s[1..].iter_mut().next()}
    pub fn past(s:&mut [i32])->Option<&mut i32> {if s.is_empty() {return None;} s[2..].iter_mut().next()}
    pub fn empty(s:&mut [i32])->Option<&mut i32> {if !s.is_empty() {return None;} s[1..].iter_mut().next()}
    pub fn end<'a>(s:&'a mut [i32;1])->Option<&'a mut i32> {s[1..].iter_mut().next()}
    pub fn noted(s:&mut [i32;2])->Option<&mut i32> {s[1..].iter_mut() /* keep */.next()}
}
";
    for edition in [rsc_syntax::Edition::E2021, rsc_syntax::Edition::E2024] {
        let tree = rsc_syntax::parse(source, edition);
        let input = Input {
            tree: &tree,
            unit: b"values",
            context: b"stock",
        };
        let facts = Analysis::new(input).unwrap();
        let methods = facts.methods(input).unwrap();
        let hits = tree
            .root()
            .descendants()
            .filter_map(|node| element_access(node, methods).unwrap())
            .collect::<Vec<_>>();
        let rejected = hits
            .iter()
            .enumerate()
            .filter_map(|(i, h)| h.rejected_shared_borrow().map(|s| (i, s)))
            .collect::<Vec<_>>();
        assert_eq!(
            rejected,
            [
                (14, "s.get(1)".to_owned()),
                (16, "s.get(1)".to_owned()),
                (19, "s.get(1)".to_owned())
            ]
        );
        let edits = hits.iter().map(|hit| hit.suggestion()).collect::<Vec<_>>();
        let observed = hits
            .iter()
            .zip(&edits)
            .map(|(h, s)| (h.rule, s.as_deref()))
            .collect::<Vec<_>>();
        assert_eq!(
            observed,
            [
                (LAST, None),
                (NEXT, None),
                (NEXT, Some("s.first()")),
                (GET_FIRST, Some("p.first()")),
                (LAST, Some("p.last()")),
                (LAST, None),
                (NEXT, Some("p.get(1)")),
                (NEXT, Some("p.get(2)")),
                (NEXT, None),
                (LAST, Some("s.last()")),
                (NEXT, Some("s.get(1)")),
                (LAST, None),
                (LAST, None),
                (NEXT, Some("s.first_mut()")),
                (NEXT, Some("s.get_mut(1)")),
                (NEXT, None),
                (NEXT, Some("s.get_mut(1)")),
                (NEXT, None),
                (NEXT, None),
                (NEXT, Some("s.get_mut(1)")),
                (NEXT, None),
            ],
            "{edition:?}"
        );
    }
}

/// Independent nested rules must keep separate levels and ranges. An edit must keep comments outside its range.
/// A change to an iterator binding revokes the old selection even when the expression keeps the same bytes.
#[test]
fn iterator_edits_and_policy() {
    use rsc_analysis::{Analysis, Input};
    use rsc_lint::clippy::{Decision, SourcePolicy, iterator_call};
    let src = br"
#[deny(clippy::iter_skip_next)]
#[allow(clippy::iter_skip_zero)]
fn both(s: &[u8]) { let _ = s.iter().skip(0).next(); }
fn kept(s: &[u8]) { let _ = s.iter().nth(/* keep */0); }
fn lost(s: &[u8]) { let _ = s.iter() /* keep */.nth(0); }
fn count(s: &str) { let _ = s.bytes(/* keep */).count(); }
fn text(s: &str) { let _ = s.bytes().nth(0); }
fn step(s: &[i32]) { const N: usize = 1; let _ = s.iter().step_by(N); }
fn other(s: &[i32]) { let s = s.iter(); let _ = s.skip(0); }
";
    let tree = rsc_syntax::parse(src, rsc_syntax::Edition::E2021);
    let input = Input {
        unit: b"lib",
        context: b"policy",
        tree: &tree,
    };
    let analysis = Analysis::new(input).unwrap();
    let resolved = analysis.methods(input).unwrap();
    let policy = SourcePolicy::read(&tree, 4096, |_| false).unwrap();
    let mut seen = Vec::new();
    let mut missing = Vec::new();
    for node in tree.root().descendants() {
        let hit = match iterator_call(node, resolved) {
            Ok(Some(hit)) => hit,
            Ok(None) => continue,
            Err(r) => {
                missing.push(&src[r]);
                continue;
            }
        };
        let entry = rsc_lint::catalog::clippy(hit.rule).unwrap();
        let level = policy.at(hit.range.start, entry.name, entry.groups, Warn).unwrap();
        let proposal = hit.suggestion.map(|(r, _, text)| (&src[r], text));
        seen.push((hit.rule, level, &src[hit.range], proposal));
    }
    let warn = Decision::Level(Warn);
    assert_eq!(missing, [b"s.skip(0)".as_slice()]);
    assert_eq!(
        seen,
        [
            (
                "clippy::iter_skip_next",
                Decision::Level(Deny),
                b".skip(0).next()".as_slice(),
                Some((b".skip(0).next()".as_slice(), ".nth(0)".to_owned()))
            ),
            (
                "clippy::iter_skip_zero",
                Decision::Level(Allow),
                b"0",
                Some((b"0", "1".to_owned()))
            ),
            (
                "clippy::iter_nth",
                warn.clone(),
                b"s.iter().nth(/* keep */0)",
                Some((b"iter().nth", "get".to_owned()))
            ),
            ("clippy::iter_nth", warn.clone(), b"s.iter() /* keep */.nth(0)", None),
            (
                "clippy::bytes_count_to_len",
                warn.clone(),
                b"s.bytes(/* keep */).count()",
                None
            ),
            (
                "clippy::bytes_nth",
                warn,
                b"s.bytes().nth(0)",
                Some((b"s.bytes().nth(0)", "s.as_bytes().get(0).copied()".to_owned()))
            ),
        ]
    );
}

/// A custom nth can do observable work. A borrow can postpone the destructor of a consumed iterator.
/// Reject those edits even when the driver marks them automatic. Keep the exact inner range of a slice edit.
#[test]
fn checked_iterator_changes() {
    use rsc_analysis::{Analysis, Input};
    use rsc_lint::clippy::method_edit;
    let src = br"
fn opaque(mut s: impl Iterator<Item = u8> + Clone) {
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
}
fn items(a: &mut [i32], n: usize, t: &str) {
    let _ = a.iter_mut().count();
    let _ = a.iter_mut().nth(/* keep */n);
    let _ = a.iter() /* keep */ .nth(n);
    let _ = a.iter().skip(0).next();
    let _ = a.iter().filter(|&&x| x > 0).next();
    let _ = a.iter().filter(move |&&x| x > 0).next();
    let _ = a.iter().step_by(0);
    let _ = a.iter().skip(t.bytes().count()).next();
}
";
    for edition in [rsc_syntax::Edition::E2021, rsc_syntax::Edition::E2024] {
        let tree = rsc_syntax::parse(src, edition);
        let input = Input {
            unit: b"lib",
            context: b"effects",
            tree: &tree,
        };
        let analysis = Analysis::new(input).unwrap();
        let methods = analysis.methods(input).unwrap();
        let edits = tree
            .root()
            .descendants()
            .filter_map(|node| method_edit(node, methods).expect("resolved method"))
            .collect::<Vec<_>>();
        let got = edits
            .iter()
            .map(|edit| {
                let at = |range| str::from_utf8(&src[range]).unwrap();
                (
                    edit.rule,
                    at(edit.primary.clone()),
                    at(edit.range.clone()),
                    edit.replacement.as_str(),
                )
            })
            .collect::<Vec<_>>();
        let whole = |rule, text, edit| (rule, text, text, edit);
        assert_eq!(
            got,
            [
                whole("clippy::iter_nth_zero", "s.chars().nth(0)", "s.chars().next()"),
                whole("clippy::bytes_count_to_len", "s.bytes().count()", "s.len()"),
                whole("clippy::bytes_nth", "s.bytes().nth(n)", "s.as_bytes().get(n).copied()"),
                whole("clippy::needless_as_bytes", "s.as_bytes().len()", "s.len()"),
                whole("clippy::iter_count", "a.iter_mut().count()", "a.len()"),
                (
                    "clippy::iter_nth",
                    "a.iter_mut().nth(/* keep */n)",
                    "iter_mut().nth",
                    "get_mut"
                ),
                whole("clippy::iter_skip_next", ".skip(0).next()", ".nth(0)"),
                whole(
                    "clippy::filter_next",
                    "a.iter().filter(|&&x| x > 0).next()",
                    "a.iter().find(|&&x| x > 0)"
                ),
                whole(
                    "clippy::iter_skip_next",
                    ".skip(t.bytes().count()).next()",
                    ".nth(t.bytes().count())"
                ),
                whole("clippy::bytes_count_to_len", "t.bytes().count()", "t.len()"),
            ]
        );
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
