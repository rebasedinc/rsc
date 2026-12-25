//! Conditional attributes share the direct rule's identity, scope and budget.

use rsc_lint::{
    CheckError, Level, Limits, Origin, PreparedModule, RuleFile, RuleLimit, Rules, UNFULFILLED_EXPECTATION,
};
use rsc_syntax::{Edition, parse};

const POLICY: &[u8] = include_bytes!("fixtures/repository.rules");
const DIRECT: &[u8] = b"v1 workspace::a attribute allow => A.";
const BOTH: &[u8] = b"v1 workspace::a attribute allow including(cfg_attr) => A.";
const EDITIONS: [Edition; 4] = [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024];

fn rules(bytes: &'static [u8]) -> Rules<'static> {
    Rules::compile(&[RuleFile { name: "team", bytes }], |_, level| level).expect("valid workspace rule")
}

/// A nested attribute owns its arguments. Sharing a sibling's reason hides a real violation.
/// The payload starts at the raw identifier and excludes the comma and outer delimiters.
#[test]
fn conditional_siblings_keep_independent_ranges() {
    let policy = rules(POLICY);
    let src =
        br##"#![cfg_attr(any(windows, unix), allow(a), cfg_attr(feature = "x", r#expect /* y */ (b), expect(c, reason = r#"a,b"#)), allow(d),)]
fn f() {}"##;
    for edition in EDITIONS {
        let tree = parse(src, edition);
        let checked = policy.check_file(&tree, Limits::default()).unwrap();
        checked
            .verify_example("workspace::handwritten_allow", &[32..40, 119..127])
            .unwrap();
        checked
            .verify_example("workspace::expect_reason", std::slice::from_ref(&(66..86)))
            .unwrap();
        assert_eq!(checked.work().predicates, 4);
    }
}

/// Only a complete, simple payload can match. Looking through every group would lint the condition,
/// qualified paths, unrelated arguments, strings and macro inputs as if they were attributes.
#[test]
fn payload_selection_skips_unrelated_syntax() {
    let src = br#"
#[cfg_attr(allow(predicate), other(allow(hidden)), path::allow(x), doc = "expect(x)", /* allow(x) */ test)]
#[cfg_attr(all(), derive(Clone), nested(cfg_attr(flag, expect(x))), expect(x, reason = "why"))]
fn f() { m!(#[cfg_attr(feature, allow(x))]); }
"#;
    let policy = rules(POLICY);
    for edition in EDITIONS {
        let tree = parse(src, edition);
        let checked = policy.check_file(&tree, Limits::default()).unwrap();
        assert_eq!(checked.findings(), []);
        assert_eq!(checked.work().predicates, 1);
    }
}

/// A change of selector alone must invalidate previous matches and nonmatches.
/// Another direct rule must keep its own matches without dispatch on the payloads.
#[test]
fn changing_coverage_rechecks_only_the_selected_rule() {
    let initial = rules(b"v1 workspace::a attribute allow => A.\nv1 workspace::b attribute allow => B.");
    let extended =
        rules(b"v1 workspace::a attribute allow including(cfg_attr) => A.\nv1 workspace::b attribute allow => B.");
    let tree = parse(
        b"#[cfg_attr(windows, allow(a), allow(b))] #[allow(c)] fn f() {}",
        Edition::E2024,
    );
    let limits = Limits::default();
    let first = initial.check_file(&tree, limits).unwrap();
    assert_eq!(first.work().predicates, 2);
    let direct = std::slice::from_ref(&(41..52));
    first.verify_example("workspace::a", direct).unwrap();
    let both = extended.recheck(&first, limits).unwrap();
    both.verify_example("workspace::a", &[20..28, 30..38, 41..52]).unwrap();
    both.verify_example("workspace::b", direct).unwrap();
    assert_eq!(both.work().predicates, 3);
    assert_eq!(both.findings(), extended.check(&tree, limits).unwrap());
    let reverted = initial.recheck(&both, limits).unwrap();
    assert_eq!(reverted.work().predicates, 1);
    assert_eq!(reverted.findings(), first.findings());
    let off = Rules::compile(
        &[RuleFile {
            name: "team",
            bytes: BOTH,
        }],
        |name, level| {
            if name == "workspace::a" { Level::Allow } else { level }
        },
    )
    .unwrap();
    let disabled = off.recheck(&both, limits).unwrap();
    assert_eq!(disabled.work().predicates, 0);
    assert_eq!(disabled.findings(), []);
}

/// An inert native marker controls the owner. Its own payload cannot fulfill the marker.
/// The next item is outside that scope, even when both attributes use different target conditions.
#[test]
fn native_expectations_keep_their_scope() {
    let tree = parse(
        br#"#[cfg_attr(any(), expect(workspace::a, reason = "ok"))] #[cfg_attr(windows, allow(x))] fn f() {}
#[cfg_attr(unix, allow(y))] fn g() {}"#,
        Edition::E2024,
    );
    let selected = rules(BOTH);
    let checked = selected.check_file(&tree, Limits::default()).unwrap();
    checked
        .verify_example("workspace::a", std::slice::from_ref(&(114..122)))
        .unwrap();
    let review = rules(b"v1 workspace::a attribute expect including(cfg_attr) => Review.");
    let stale = review.recheck(&checked, Limits::default()).unwrap();
    assert_eq!(stale.findings(), review.check(&tree, Limits::default()).unwrap());
    assert_eq!(stale.findings().len(), 1);
    assert_eq!(stale.findings()[0].rule, UNFULFILLED_EXPECTATION);
    assert_eq!(stale.findings()[0].range, 0..55);
}

/// Detached modules must retain unselected payloads. Losing the child's attribute leaves a stale parent marker.
/// The same links must also work when the original policy already selected the payload.
#[test]
fn a_detached_child_uses_the_current_selection() {
    let direct = rules(DIRECT);
    let both = rules(BOTH);
    let limits = Limits::default();
    fn prepare<'a>(policy: &'a Rules<'static>, bytes: &[u8]) -> PreparedModule<'a, 'static> {
        let tree = parse(bytes, Edition::E2024);
        policy.prepare_module(&tree, Limits::default().work).unwrap()
    }
    for (initial, next, stale) in [(&direct, &both, true), (&both, &direct, false)] {
        let root = prepare(
            initial,
            br#"#[cfg_attr(any(), expect(workspace::a, reason = "ok"))] mod child;"#,
        );
        let child = prepare(initial, b"#[cfg_attr(windows, expect(a), allow(b))] fn f() {}");
        assert_eq!(child.work().predicates, usize::from(!stale));
        let linked = root.check_linked(0, limits, |_, _| Some((1, &child))).unwrap();
        assert_eq!(linked.findings()[&0].len(), usize::from(stale));
        assert!(linked.findings()[&1].is_empty());
        let revised = linked.recheck(next, limits).unwrap();
        assert_eq!(revised[&0].len(), usize::from(!stale));
        assert!(revised[&1].is_empty());
    }
}

/// An exhausted finding budget must identify the second payload and its own rule.
/// Reporting the whole wrapper would hide which attribute prevented a complete check.
#[test]
fn the_output_limit_identifies_the_payload() {
    let tree = parse(
        b"#[cfg_attr(windows, allow(a), allow(b))] #[allow(c)] fn f() {}",
        Edition::E2024,
    );
    let limits = Limits {
        findings: 1,
        ..Limits::default()
    };
    assert_eq!(
        rules(BOTH).check(&tree, limits),
        Err(CheckError::RuleLimit {
            limit: RuleLimit::Findings,
            rule: "workspace::a",
            origin: Origin::Workspace {
                file: "team",
                range: 3..15
            },
            range: 30..38
        })
    );
}

/// An unrelated insertion moves unselected payloads. Losing the conditional flag would expose them
/// to direct rules after the tree leaves scope. Losing the reason would expose the second payload too.
#[test]
fn a_reused_item_relocates_each_payload_and_reason() {
    let direct = rules(b"v1 workspace::a attribute expect => A.");
    let selected = rules(b"v1 workspace::a attribute expect including(cfg_attr) without(reason) => A.");
    let limits = Limits::default();
    let moved = br#"fn new() {}
#[cfg_attr(windows, expect(a), expect(b, reason = "ok"))] fn f() {}"#;
    let prepared = {
        let before = parse(&moved[12..], Edition::E2024);
        let after = parse(moved, Edition::E2024);
        let initial = direct.module_revision(&before, limits.work).unwrap();
        initial.update(&after, limits.work).unwrap().into_prepared()
    };
    assert_eq!(prepared.work().reused_items, 1);
    assert_eq!(prepared.work().predicates, 0);
    let linked = prepared.check_linked(0, limits, |_, _| None).unwrap();
    let another_direct = rules(b"v1 workspace::a attribute expect => Review.");
    assert_eq!(linked.recheck(&another_direct, limits).unwrap()[&0], []);
    let findings = linked.recheck(&selected, limits).unwrap();
    assert_eq!(findings[&0].len(), 1);
    assert_eq!(findings[&0][0].range, 32..41);
    assert_eq!(
        findings[&0],
        selected.check(&parse(moved, Edition::E2024), limits).unwrap()
    );
}
