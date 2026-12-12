//! A native expectation has an effect only in the supported inert wrapper.

use rsc_lint::{
    CheckError, Level, Limits, MISPLACED_EXPECTATION as PLACEMENT, Origin, RuleFile, RuleLimit, Rules,
    UNFULFILLED_EXPECTATION,
};
use rsc_syntax::{Edition, parse};

const EDITIONS: [Edition; 4] = [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024];

/// A misplaced expectation can look like a suppression even when no current rule matches.
/// Report one original range per attribute, including when several targets share it.
#[test]
fn native_targets_outside_the_wrapper_have_one_warning() {
    let rules = Rules::compile(&[], |_, level| level).unwrap();
    for edition in EDITIONS {
        for (attr, expected) in [
            (r#"#[expect(workspace::a, reason = "case")]"#, 0..40),
            ("#![expect(sr::misplaced_expectation)]", 0..37),
            ("#[expect(clippy::x, sr::a, workspace::b)]", 0..41),
            ("#[r#expect(r#workspace /* t */ :: r#rule)]", 0..42),
            (r#"#[cfg_attr(windows, expect(workspace::a, reason = "case"))]"#, 20..57),
            (
                r#"#[cfg_attr(windows, cfg_attr(unix, expect(workspace::a, reason = "case")))]"#,
                35..72,
            ),
        ] {
            let src = format!("{attr} fn f() {{ missing(); }}");
            let tree = parse(src.as_bytes(), edition);
            let result = rules.check(&tree, Limits::default()).unwrap();
            assert_eq!(
                result
                    .iter()
                    .map(|f| (f.rule, f.level, f.range.clone(), f.expected_rule))
                    .collect::<Vec<_>>(),
                [(PLACEMENT, Level::Warn, expected, None)],
                "{edition:?} {attr}"
            );
        }
    }
}

/// Ordinary lint paths share the same argument syntax. Nested names, split colons and string contents
/// cannot identify a native target. A scan of the spelling alone would report all of them.
#[test]
fn only_complete_top_level_native_paths_count() {
    let src = br#"
#[expect(dead_code, clippy::workspace, reason = "sr::x")]
#[cfg_attr(windows, expect(unused_variables, reason = "workspace::a"))]
#[expect(workspace, other::sr::x, nested(workspace::x), sr::x::y, workspace: :a)]
#[expect(sr::Bad, workspace::a = "value", /* workspace::x */ clippy::sr)]
#[other::expect(sr::x)]
fn f() { tokens!(#[expect(workspace::a)]); }
"#;
    let rules = Rules::compile(&[], |_, level| level).unwrap();
    for edition in EDITIONS {
        assert_eq!(rules.check(&parse(src, edition), Limits::default()).unwrap(), []);
    }
}

/// A misplaced marker leaves the target visible. Correcting it must hide exactly that match.
/// Moving back to the original source must restore both findings in source order.
#[test]
fn a_placement_edit_changes_the_effect_of_the_expectation() {
    let policy = RuleFile {
        name: "team",
        bytes: b"v1 workspace::a attribute allow => A.",
    };
    let rules = Rules::compile(&[policy], |_, level| level).unwrap();
    let limits = Limits::default();
    for edition in EDITIONS {
        let before = parse(
            br#"#[expect(workspace::a, reason = "case")] #[allow(dead_code)] fn f() {}"#,
            edition,
        );
        let after = parse(
            br#"#[cfg_attr(any(), expect(workspace::a, reason = "case"))] #[allow(dead_code)] fn f() {}"#,
            edition,
        );
        let original = rules.check_file(&before, limits).unwrap();
        assert_eq!(
            original
                .findings()
                .iter()
                .map(|f| (f.rule, f.range.clone()))
                .collect::<Vec<_>>(),
            [(PLACEMENT, 0..40), ("workspace::a", 41..60)]
        );
        let fixed = original.update(&after, limits).unwrap();
        assert_eq!(fixed.findings(), []);
        assert_eq!(fixed.findings(), rules.check(&after, limits).unwrap());
        assert_eq!(fixed.update(&before, limits).unwrap().findings(), original.findings());
        let invalid = parse(b"#[cfg_attr(any(), expect(workspace::a))] fn f() {}", edition);
        assert_eq!(
            rules.check(&invalid, limits),
            Err(CheckError::InvalidExpectation(0..40))
        );
    }
}

/// The native check and a workspace rule share one attribute but have different levels and origins.
/// Disabling one must preserve the other. Exhaustion must identify the built-in and the payload.
#[test]
fn placement_keeps_its_identity_and_budget() {
    let file = RuleFile {
        name: "team",
        bytes: b"v1 workspace::b attribute expect including(cfg_attr) without(reason) => Explain.",
    };
    let compile = |level| {
        Rules::compile(&[file], |name, default| if name == PLACEMENT { level } else { default })
            .expect("valid selection")
    };
    let off = compile(Level::Allow);
    let on = compile(Level::Deny);
    let limits = Limits::default();
    let tree = parse(b"#[cfg_attr(test, expect(sr::a))] fn f() {}", Edition::E2024);
    let initial = off.check_file(&tree, limits).unwrap();
    assert_eq!(initial.findings().len(), 1);
    assert_eq!(initial.findings()[0].rule, "workspace::b");
    let checked = on.recheck(&initial, limits).unwrap();
    assert_eq!(checked.work().predicates, 0);
    assert_eq!(checked.findings(), on.check(&tree, limits).unwrap());
    assert_eq!(
        checked
            .findings()
            .iter()
            .map(|f| (f.rule, f.level, f.range.clone()))
            .collect::<Vec<_>>(),
        [(PLACEMENT, Level::Deny, 17..30), ("workspace::b", Level::Warn, 17..30)]
    );
    assert_eq!(off.recheck(&checked, limits).unwrap().findings(), initial.findings());
    assert_eq!(
        on.check(&tree, Limits { findings: 0, ..limits }),
        Err(CheckError::RuleLimit {
            limit: RuleLimit::Findings,
            rule: PLACEMENT,
            origin: Origin::BuiltIn,
            range: 17..30
        })
    );
}

/// A native expectation can suppress this warning across a module link. A corrected child leaves a
/// stale marker in the parent. Forbid must reject the parent before it can hide the child's finding.
#[test]
fn a_parent_can_expect_a_placement_warning() {
    let rules = Rules::compile(&[], |_, level| level).unwrap();
    let limits = Limits::default();
    let root = rules
        .prepare_module(
            &parse(
                br#"#[cfg_attr(any(), expect(sr::misplaced_expectation, reason = "test"))] mod child;"#,
                Edition::E2024,
            ),
            limits.work,
        )
        .unwrap();
    let child = rules
        .prepare_module(
            &parse(b"#[expect(workspace::a)] fn f() {}", Edition::E2024),
            limits.work,
        )
        .unwrap();
    let linked = root.check_linked(0, limits, |_, _| Some((1, &child))).unwrap();
    assert!(linked.findings().values().all(Vec::is_empty));
    let forbid = Rules::compile(&[], |name, level| if name == PLACEMENT { Level::Forbid } else { level }).unwrap();
    assert_eq!(
        linked.recheck(&forbid, limits),
        Err(rsc_lint::ModuleError::Check {
            module: 0,
            error: CheckError::ForbiddenExpectation(0..70)
        })
    );
    let corrected = rules
        .prepare_module(&parse(b"#[expect(dead_code)] fn f() {}", Edition::E2024), limits.work)
        .unwrap();
    let updated = root.check(0, limits, |_, _| Some((1, &corrected))).unwrap();
    assert_eq!(updated[&1], []);
    assert_eq!(
        updated[&0]
            .iter()
            .map(|f| (f.rule, f.expected_rule, f.range.clone()))
            .collect::<Vec<_>>(),
        [(UNFULFILLED_EXPECTATION, Some(PLACEMENT), 0..70)]
    );
}

/// A later request can enable the rule after a source edit and after both trees have gone away.
/// A reused item must retain the native target and move its payload with the inserted item.
#[test]
fn a_relocated_payload_remains_available_to_a_new_policy() {
    let off = Rules::compile(&[], |name, level| if name == PLACEMENT { Level::Allow } else { level }).unwrap();
    let on = Rules::compile(&[], |_, level| level).unwrap();
    let limits = Limits::default();
    let src = b"fn pad() {}\n#[cfg_attr(test, expect(sr::a))] fn f() {}";
    let moved = {
        let old = parse(&src[12..], Edition::E2024);
        let next = parse(src, Edition::E2024);
        let original = off.module_revision(&old, limits.work).unwrap();
        original.update(&next, limits.work).unwrap().into_prepared()
    };
    assert_eq!(moved.work().reused_items, 1);
    let linked = moved.check_linked(0, limits, |_, _| None).unwrap();
    assert_eq!(linked.findings()[&0], []);
    let updated = linked.recheck(&on, limits).unwrap();
    assert_eq!(updated[&0], on.check(&parse(src, Edition::E2024), limits).unwrap());
    assert_eq!(updated[&0].len(), 1);
    assert_eq!(updated[&0][0].range, 29..42);
}
