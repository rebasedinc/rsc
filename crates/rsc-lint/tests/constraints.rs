//! Literal cases for the versioned rule reader and the borrowed-tree entry point.

use rsc_lint::{CheckError, DefinitionProblem, Level, Limits, RuleFile, Rules};
use rsc_syntax::{Edition, parse};
use std::ops::Range;

const POLICY: &[u8] = include_bytes!("fixtures/repository.rules");
const SOURCE: &[u8] = include_bytes!("fixtures/checkout.rs");

fn registry(bytes: &[u8], level: Level) -> Rules<'_> {
    Rules::compile(
        &[RuleFile {
            name: "workspace.rules",
            bytes,
        }],
        |_, _| level,
    )
    .expect("valid example definitions")
}

fn findings<'a>(rules: &Rules<'a>, source: &[u8], edition: Edition) -> Vec<(&'a str, Range<usize>, Level)> {
    rules
        .check(&parse(source, edition), Limits::default())
        .expect("complete syntax and policy")
        .into_iter()
        .map(|f| (f.rule, f.range, f.level))
        .collect()
}

/// A type error leaves structural findings available in every edition.
/// Comments, strings, macro input, and a scoped expectation must preserve the two literal ranges.
#[test]
fn checkout_rules_use_the_original_source_ranges() {
    let rules = registry(POLICY, Level::Deny);
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        assert_eq!(
            findings(&rules, SOURCE, edition),
            [
                ("workspace::handwritten_allow", 0..19, Level::Deny),
                ("workspace::expect_reason", 30..50, Level::Deny),
            ]
        );
    }
}

/// Workspace definitions can change while a caller retains a syntax tree.
/// The same rule name must use the new predicate, message, and level.
#[test]
fn a_rule_edit_reuses_the_tree_and_replaces_its_findings() {
    let tree = parse(
        b"#[allow(dead_code)]\nfn a() {}\n#[expect(dead_code)]\nfn b() {}",
        Edition::E2024,
    );
    for (definition, level, expected, message) in [
        (
            "v1 workspace::policy attribute allow => First.",
            Level::Warn,
            0..19,
            "First.",
        ),
        (
            "v1 workspace::policy attribute expect without(reason) => Second.",
            Level::Deny,
            30..50,
            "Second.",
        ),
    ] {
        let rules = registry(definition.as_bytes(), level);
        let rows = rules.check(&tree, Limits::default()).expect("valid tree and policy");
        assert_eq!(
            rows.into_iter()
                .map(|f| (f.rule, f.range, f.level, f.message))
                .collect::<Vec<_>>(),
            [("workspace::policy", expected, level, message)]
        );
    }
    let off = registry(POLICY, Level::Allow);
    assert!(!off.needs_syntax());
    assert_eq!(off.check(&tree, Limits { work: 0, findings: 0 }), Ok(Vec::new()));
}

/// A reason is a direct string assignment in the attribute arguments.
/// A nested reason or a lint name ending in reason must not satisfy the predicate.
#[test]
fn reason_fields_follow_token_boundaries() {
    let rules = registry(POLICY, Level::Warn);
    for (source, expected) in [
        ("// é\n#[expect(clippy::reason)]\nfn f() {}", Some(6..31)),
        ("#[expect(dead_code /* reason = \"seen\" */)]\nfn f() {}", Some(0..42)),
        ("#[expect(call(reason = \"seen\"))]\nfn f() {}", Some(0..32)),
        ("#[r#expect(dead_code, reason /* why */ = r#\"a,b\"#)]\nfn f() {}", None),
    ] {
        assert_eq!(
            findings(&rules, source.as_bytes(), Edition::E2024)
                .into_iter()
                .map(|(_, range, _)| range)
                .collect::<Vec<_>>(),
            expected.into_iter().collect::<Vec<_>>()
        );
    }
}

/// An enclosing item expectation applies to its descendants and ends before its sibling.
/// Two matching rules must retain separate identities even when their findings have the same span.
#[test]
fn expectations_end_at_the_owning_item() {
    let rules = registry(
        b"v1 workspace::z attribute allow => Z.\nv1 workspace::a attribute allow => A.",
        Level::Warn,
    );
    let src =
        b"#[cfg_attr(any(), expect(workspace::z, reason = \"case\"))]\nmod one { #[allow(dead_code)] fn f() {} }\n#[allow(dead_code)] fn g() {}";
    assert_eq!(
        findings(&rules, src, Edition::E2024),
        [
            ("workspace::a", 68..87, Level::Warn),
            ("workspace::a", 100..119, Level::Warn),
            ("workspace::z", 100..119, Level::Warn),
        ]
    );
}

/// A malformed rule must identify its file, rule, and original byte offset.
/// CRLF, earlier multibyte text, and a duplicate in a second file must preserve origin identity.
#[test]
fn definition_errors_keep_physical_locations() {
    for (bytes, problem, span) in [
        (
            &b"v2 workspace::a attribute allow => A."[..],
            DefinitionProblem::Version,
            0..2,
        ),
        (
            b"v1 workspace::a resolved_method clone => A.",
            DefinitionProblem::Input,
            16..31,
        ),
        (
            b"v1 workspace::a attribute allow unknown => A.",
            DefinitionProblem::Predicate,
            32..39,
        ),
        (
            b"v1 workspace::a attribute allow including(cfg_attr) including(cfg_attr) => A.",
            DefinitionProblem::Predicate,
            52..71,
        ),
        (
            b"v1 workspace::a attribute allow without(reason) including(cfg_attr) => A.",
            DefinitionProblem::Predicate,
            48..67,
        ),
        (
            "v1 workspace::ok attribute allow => é.\r\nv1 workspace::a type T => B.".as_bytes(),
            DefinitionProblem::Input,
            57..61,
        ),
        (
            b"v1 workspace::ok attribute allow => OK.\r\nv1 workspace::a attribute allow => \xff",
            DefinitionProblem::Encoding,
            76..77,
        ),
        (
            b"v1 workspace::a attribute allow => A.\r",
            DefinitionProblem::Message,
            37..38,
        ),
        (
            "v1 workspace::a attribute allow => é\u{85}B.\r\n".as_bytes(),
            DefinitionProblem::Message,
            37..39,
        ),
        (
            b"v1 workspace::a attribute allow =>   \r\n",
            DefinitionProblem::Message,
            37..37,
        ),
        (
            b"v2 workspace::a attribute allow => First.\nv1 workspace::b attribute allow => \xff",
            DefinitionProblem::Version,
            0..2,
        ),
    ] {
        let err =
            Rules::compile(&[RuleFile { name: "mine", bytes }], |_, level| level).expect_err("invalid definition");
        assert_eq!(
            (err.file, err.rule, err.problem, err.range),
            ("mine", Some("workspace::a"), problem, span)
        );
    }
    let file = |name| RuleFile {
        name,
        bytes: b"v1 workspace::a attribute allow => Example.",
    };
    let duplicate = Rules::compile(&[file("one"), file("two")], |_, _| Level::Allow).expect_err("duplicate name");
    assert_eq!(
        (duplicate.file, duplicate.rule, duplicate.range),
        ("two", Some("workspace::a"), 3..15)
    );
    assert_eq!(
        duplicate.problem,
        DefinitionProblem::Duplicate(rsc_lint::Origin::Workspace {
            file: "one",
            range: 3..15
        })
    );
}

/// A selection shares its definition byte budget across files.
/// A request split into several valid files must still identify the first file beyond that budget.
#[test]
fn definition_bytes_are_bounded_across_files() {
    let half = vec![b' '; 512 * 1024];
    let files = [
        RuleFile {
            name: "one",
            bytes: &half,
        },
        RuleFile {
            name: "two",
            bytes: &half,
        },
        RuleFile {
            name: "three",
            bytes: b"\n",
        },
    ];
    let err = Rules::compile(&files, |_, level| level).expect_err("the third file exceeds 1 MiB");
    assert_eq!(
        (err.file, err.rule, err.range, err.problem),
        ("three", None, 0..0, DefinitionProblem::Limit)
    );
}

/// Built-ins have their own identities. Counting them against the workspace would reject a valid
/// last definition. A disabled workspace rule must still count towards the definition limit.
#[test]
fn builtins_do_not_reduce_workspace_capacity() {
    use std::fmt::Write;

    let mut definitions = String::new();
    for i in 0..1024 {
        writeln!(
            definitions,
            "v1 workspace::r{i} attribute a{i} including(cfg_attr) => Review."
        )
        .unwrap();
    }
    let files = [
        RuleFile {
            name: "full",
            bytes: definitions.as_bytes(),
        },
        RuleFile {
            name: "next",
            bytes: b"v1 workspace::extra attribute allow => Review.",
        },
    ];
    for level in [Level::Warn, Level::Allow] {
        let full = Rules::compile(&files[..1], |_, _| level).unwrap();
        let tree = parse(b"#[cfg_attr(unix, a1023(ok))] fn f() {}", Edition::E2024);
        let found = full.check(&tree, Limits::default()).unwrap();
        if level == Level::Warn {
            assert_eq!(
                found.iter().map(|f| (f.rule, f.range.clone())).collect::<Vec<_>>(),
                [("workspace::r1023", 17..26)]
            );
        } else {
            assert!(!full.needs_syntax());
            assert!(found.is_empty());
        }
        let err = Rules::compile(&files, |_, _| level).unwrap_err();
        assert_eq!(
            (err.problem, err.file, err.rule, err.range),
            (DefinitionProblem::Limit, "next", Some("workspace::extra"), 3..19)
        );
    }
}

/// An invalid expectation or a spent budget must never produce a clean or partial success.
#[test]
fn incomplete_requests_report_their_cause() {
    let rules = registry(b"v1 workspace::a attribute allow => A.", Level::Deny);
    let stale = b"#[cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nfn f() {}";
    let tree = parse(stale, Edition::E2024);
    let stale = rules
        .check(&tree, Limits::default())
        .expect("stale policy is a finding");
    assert_eq!(
        stale
            .into_iter()
            .map(|f| (f.rule, f.level, f.range, f.expected_rule))
            .collect::<Vec<_>>(),
        [(
            rsc_lint::UNFULFILLED_EXPECTATION,
            Level::Deny,
            0..57,
            Some("workspace::a")
        )]
    );
    let locked = registry(b"v1 workspace::a attribute allow => A.", Level::Forbid);
    assert_eq!(
        locked.check(&tree, Limits::default()),
        Err(CheckError::ForbiddenExpectation(0..57))
    );
    let bad = parse(b"#[cfg_attr(any(), expect(workspace::a))]\nfn f() {}", Edition::E2024);
    assert_eq!(
        rules.check(&bad, Limits::default()),
        Err(CheckError::InvalidExpectation(0..40))
    );
    let unknown = parse(
        b"#[cfg_attr(any(), expect(workspace::b, reason = \"case\"))]\nfn f() {}",
        Edition::E2024,
    );
    assert_eq!(
        rules.check(&unknown, Limits::default()),
        Err(CheckError::UnknownExpectation(0..57))
    );
    let tree = parse(b"#[allow(dead_code)] fn f() {}", Edition::E2024);
    assert_eq!(
        rules.check(&tree, Limits { work: 0, findings: 1 }),
        Err(CheckError::Work(0..29))
    );
    assert_eq!(
        rules.check(
            &tree,
            Limits {
                findings: 0,
                ..Limits::default()
            }
        ),
        Err(CheckError::RuleLimit {
            limit: rsc_lint::RuleLimit::Findings,
            rule: "workspace::a",
            origin: rsc_lint::Origin::Workspace {
                file: "workspace.rules",
                range: 3..15
            },
            range: 0..19,
        })
    );
}

/// Disabling the target of an expectation must preserve other rules that match the directive.
/// An expectation with an external module in its scope needs evidence from that module.
#[test]
fn disabled_and_external_scope_have_distinct_results() {
    let definitions = b"v1 workspace::a attribute allow => A.\nv1 workspace::directive attribute cfg_attr => Review.";
    let rules = Rules::compile(
        &[RuleFile {
            name: "policy",
            bytes: definitions,
        }],
        |name, default| if name == "workspace::a" { Level::Allow } else { default },
    )
    .expect("valid policies");
    let src = b"#[cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nfn f() {}";
    assert_eq!(
        findings(&rules, src, Edition::E2024),
        [("workspace::directive", 0..57, Level::Warn)]
    );
    let active = registry(definitions, Level::Warn);
    let tree = parse(
        b"#![cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nmod child;",
        Edition::E2024,
    );
    assert_eq!(
        active.check(&tree, Limits::default()),
        Err(CheckError::ExternalModule(59..69))
    );
    let tree = parse(
        b"#![cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\npub unsafe mod child;",
        Edition::E2024,
    );
    assert_eq!(
        active.check(&tree, Limits::default()),
        Err(CheckError::ExternalModule(59..80))
    );
}

/// Removing a workspace rule must identify its old directive even when the registry has only built-ins.
/// A stale directive must coexist with an ordinary finding when the rule still exists.
#[test]
fn expected_rules_keep_their_identity_across_policy_changes() {
    let file = RuleFile {
        name: "policy",
        bytes: b"v1 workspace::a attribute allow => Review.",
    };
    let tree = parse(
        b"#[cfg_attr(any(), expect(workspace::a, reason = \"old\"))]\nfn retired() {}\n#[allow(dead_code)] fn active() {}",
        Edition::E2024,
    );
    let rules = Rules::compile(&[file], |_, default| default).expect("valid policy");
    assert_eq!(
        rules
            .check(&tree, Limits::default())
            .expect("complete source")
            .into_iter()
            .map(|f| (f.rule, f.level, f.range, f.expected_rule))
            .collect::<Vec<_>>(),
        [
            (
                rsc_lint::UNFULFILLED_EXPECTATION,
                Level::Warn,
                0..56,
                Some("workspace::a")
            ),
            ("workspace::a", Level::Warn, 73..92, None),
        ]
    );
    let removed = Rules::compile(&[], |_, default| default).expect("valid empty selection");
    assert!(removed.needs_syntax());
    assert_eq!(
        removed.check(&tree, Limits::default()),
        Err(CheckError::UnknownExpectation(0..56))
    );
    let malformed = parse(
        b"#[cfg_attr(any(), expect(workspace: :a, reason = \"old\"))]\n#[allow(dead_code)] fn active() {}",
        Edition::E2024,
    );
    assert_eq!(
        rules.check(&malformed, Limits::default()),
        Err(CheckError::InvalidExpectation(0..57))
    );
}

/// The handwritten-allow rule includes crate and field attributes.
/// An evaluator restricted to leading function attributes would report a false clean result.
#[test]
fn inner_and_field_attributes_keep_their_owners() {
    let rules = registry(POLICY, Level::Deny);
    let source = b"#![allow(dead_code)]\nstruct S { #[allow(dead_code)] item: u8 }";
    assert_eq!(
        findings(&rules, source, Edition::E2024),
        [
            ("workspace::handwritten_allow", 0..20, Level::Deny),
            ("workspace::handwritten_allow", 32..51, Level::Deny),
        ]
    );
}

/// Macro input stays opaque. A rule after a large token tree must still run within the same budget.
#[test]
fn macro_payload_size_adds_no_lint_visits() {
    let rules = registry(POLICY, Level::Warn);
    for groups in [1, 256] {
        let source = format!("fn f() {{ tokens!{{{}}}; }}\n", "(#[allow(unused)])".repeat(groups));
        let start = source.len();
        let source = source + "#[allow(dead_code)] fn check() {}";
        let tree = parse(source.as_bytes(), Edition::E2024);
        let rows = rules
            .check(&tree, Limits { work: 96, findings: 1 })
            .expect("the macro payload consumes no lint visits");
        assert_eq!(
            rows.into_iter().map(|f| (f.rule, f.range)).collect::<Vec<_>>(),
            [("workspace::handwritten_allow", start..start + 19)]
        );
    }
}
