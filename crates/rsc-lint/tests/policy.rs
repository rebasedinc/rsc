//! Policy changes on one parsed file through the public revision API.

use rsc_lint::{CheckError, Level, Limits, Origin, RuleFile, RuleLimit, Rules, UNFULFILLED_EXPECTATION, Work};
use rsc_syntax::{Edition, parse};

const INITIAL: RuleFile<'static> = RuleFile {
    name: "first",
    bytes: b"v1 workspace::a attribute allow => A.\nv1 workspace::b attribute expect without(reason) => B.",
};

/// A rule edit must evaluate only the changed predicate. Reordering definitions must preserve identities.
/// The unchanged rule has both a match and a nonmatch on the new rule's attribute.
#[test]
fn changed_predicates_keep_other_matches_and_nonmatches() {
    let old = Rules::compile(&[INITIAL], |_, level| level).unwrap();
    let file = RuleFile {
        name: "second",
        bytes:
            b"v1 workspace::b attribute expect without(reason) => Explain.\nv1 workspace::a attribute expect => Review.",
    };
    let next = Rules::compile(&[file], |name, level| match name {
        "workspace::b" => Level::Deny,
        _ => level,
    })
    .unwrap();
    let source =
        b"#[allow(dead_code)] fn f() {}\n#[expect(unused)] fn g() {}\n#[expect(unused, reason = \"ok\")] fn h() {}";
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        let saved = old.check_file(&tree, Limits::default()).unwrap();
        let updated = next.recheck(&saved, Limits::default()).unwrap();
        assert_eq!(updated.findings(), next.check(&tree, Limits::default()).unwrap());
        assert_eq!(
            updated
                .findings()
                .iter()
                .map(|f| (f.rule, f.message, f.level, f.range.clone()))
                .collect::<Vec<_>>(),
            [
                ("workspace::a", "Review.", Level::Warn, 30..47),
                ("workspace::b", "Explain.", Level::Deny, 30..47),
                ("workspace::a", "Review.", Level::Warn, 58..90),
            ]
        );
        assert_eq!(updated.work().predicates, 2);
        let moved = parse(&source[30..], edition);
        let moved_result = updated.update(&moved, Limits::default()).unwrap();
        assert_eq!(moved_result.findings(), next.check(&moved, Limits::default()).unwrap());
        assert_eq!(moved_result.work().predicates, 0);
        assert_eq!(saved.findings()[0].rule, "workspace::a");
        assert_eq!(saved.findings()[0].range, 0..19);
    }
}

/// Message changes and disabling a rule need no tree walk.
/// A cached match must use the new severity, message, and definition location.
#[test]
fn metadata_and_disabled_rules_do_not_visit_syntax() {
    let original = Rules::compile(&[INITIAL], |_, level| level).unwrap();
    let tree = parse(b"#[allow(dead_code)] #[expect(unused)] fn f() {}", Edition::E2024);
    let saved = original.check_file(&tree, Limits::default()).unwrap();
    let policy = Rules::compile(
        &[RuleFile {
            name: "current",
            bytes: b"v1 workspace::b attribute expect without(reason) => Why?\nv1 workspace::a attribute allow => A.",
        }],
        |name, _| {
            if name == "workspace::a" {
                Level::Allow
            } else {
                Level::Deny
            }
        },
    )
    .unwrap();
    let update = policy.recheck(&saved, Limits::default()).unwrap();
    assert_eq!(update.findings(), policy.check(&tree, Limits::default()).unwrap());
    assert_eq!(
        update
            .findings()
            .iter()
            .map(|f| (f.rule, f.message, f.level, f.range.clone()))
            .collect::<Vec<_>>(),
        [("workspace::b", "Why?", Level::Deny, 20..37)]
    );
    assert_eq!(update.work(), Work::default());
    assert_eq!(
        policy
            .recheck(
                &saved,
                Limits {
                    findings: 0,
                    ..Limits::default()
                }
            )
            .unwrap_err(),
        CheckError::RuleLimit {
            limit: RuleLimit::Findings,
            rule: "workspace::b",
            origin: Origin::Workspace {
                file: "current",
                range: 3..15
            },
            range: 20..37,
        }
    );
    let restored = original.recheck(&update, Limits::default()).unwrap();
    assert_eq!(restored.findings(), saved.findings());
    assert_eq!(restored.work().predicates, 1);
}

/// Changing one predicate can invalidate its own expectation. An untouched match on the same item stays suppressed.
/// Removing or forbidding a referenced rule must identify the directive even when the previous result was empty.
#[test]
fn policy_changes_preserve_expectation_ownership() {
    let old = Rules::compile(&[INITIAL], |_, level| level).unwrap();
    let tree = parse(
        b"#[cfg_attr(any(), expect(workspace::a, reason = \"test\"))]\n#[allow(dead_code)] fn f() {}",
        Edition::E2024,
    );
    let saved = old.check_file(&tree, Limits::default()).unwrap();
    assert_eq!(saved.findings(), []);
    let changed = Rules::compile(
        &[RuleFile {
            name: "new",
            bytes: b"v1 workspace::a attribute expect => A.",
        }],
        |_, l| l,
    )
    .unwrap();
    let updated = changed.recheck(&saved, Limits::default()).unwrap();
    assert_eq!(updated.findings(), changed.check(&tree, Limits::default()).unwrap());
    assert_eq!(
        updated
            .findings()
            .iter()
            .map(|f| (f.rule, f.expected_rule, f.range.clone()))
            .collect::<Vec<_>>(),
        [(UNFULFILLED_EXPECTATION, Some("workspace::a"), 0..57)]
    );
    let removed = Rules::compile(&[], |_, level| level).unwrap();
    assert_eq!(
        removed.recheck(&saved, Limits::default()).unwrap_err(),
        CheckError::UnknownExpectation(0..57)
    );
    let locked = Rules::compile(&[INITIAL], |_, _| Level::Forbid).unwrap();
    assert_eq!(
        locked.recheck(&saved, Limits::default()).unwrap_err(),
        CheckError::ForbiddenExpectation(0..57)
    );
    let added = Rules::compile(
        &[
            INITIAL,
            RuleFile {
                name: "new",
                bytes: b"v1 workspace::c attribute allow => C.",
            },
        ],
        |_, l| l,
    )
    .unwrap();
    let more = added.recheck(&saved, Limits::default()).unwrap();
    assert_eq!(more.findings(), added.check(&tree, Limits::default()).unwrap());
    assert_eq!(
        more.findings()
            .iter()
            .map(|f| (f.rule, f.range.clone()))
            .collect::<Vec<_>>(),
        [("workspace::c", 58..77)]
    );
    assert_eq!(more.work().predicates, 1);
}

/// A rule can match the directive itself. A stale expectation on that range runs after the attribute rule.
/// Reordering definitions must change the first excess rule without moving the scope close.
#[test]
fn equal_ranges_replay_in_the_new_evaluation_order() {
    let first = RuleFile {
        name: "first",
        bytes: b"v1 workspace::z attribute cfg_attr => Z.",
    };
    let second = RuleFile {
        name: "second",
        bytes: b"v1 workspace::c attribute cfg_attr => C.",
    };
    let old = Rules::compile(&[INITIAL, first, second], |_, level| level).unwrap();
    let new = Rules::compile(&[second, INITIAL, first], |_, level| level).unwrap();
    let tree = parse(
        b"#[cfg_attr(any(), expect(workspace::a, reason = \"test\"))]\nfn f() {}",
        Edition::E2024,
    );
    let saved = old.check_file(&tree, Limits::default()).unwrap();
    let revised = new.recheck(&saved, Limits::default()).unwrap();
    assert_eq!(revised.work(), Work::default());
    assert_eq!(revised.findings(), new.check(&tree, Limits::default()).unwrap());
    for (limit, name) in ["workspace::c", "workspace::z", UNFULFILLED_EXPECTATION]
        .into_iter()
        .enumerate()
    {
        let limits = Limits {
            findings: limit,
            ..Limits::default()
        };
        let err = new.check(&tree, limits).unwrap_err();
        assert!(matches!(&err, CheckError::RuleLimit { rule, range, .. } if *rule == name && *range == (0..57)));
        assert_eq!(new.recheck(&saved, limits).unwrap_err(), err);
        assert_eq!(revised.update(&tree, limits).unwrap_err(), err);
    }
}

/// Adding one rule must not charge every previously rejected predicate against the new request.
/// The same tight budget must suffice with or without the old negative results.
#[test]
fn adding_one_rule_does_not_reschedule_negative_results() {
    use std::fmt::Write;
    let mut text = String::new();
    for i in 0..128 {
        writeln!(text, "v1 workspace::r{i} attribute expect without(reason) => Explain.").unwrap();
    }
    let many = RuleFile {
        name: "unchanged",
        bytes: text.as_bytes(),
    };
    let one = RuleFile {
        name: "added",
        bytes: b"v1 workspace::new attribute expect => New.",
    };
    let tree = parse(b"#[expect(unused, reason = \"ok\")] fn f() {}", Edition::E2024);
    let old = Rules::compile(&[many], |_, l| l).unwrap();
    let next = Rules::compile(&[many, one], |_, l| l).unwrap();
    let saved = old.check_file(&tree, Limits::default()).unwrap();
    assert_eq!(saved.findings(), []);
    let updated = next.recheck(&saved, Limits { work: 64, findings: 1 }).unwrap();
    assert_eq!(updated.findings(), next.check(&tree, Limits::default()).unwrap());
    assert_eq!(updated.work().predicates, 1);
    assert_eq!(
        updated
            .findings()
            .iter()
            .map(|f| (f.rule, f.range.clone()))
            .collect::<Vec<_>>(),
        [("workspace::new", 0..32)]
    );
}

/// A change to the reason predicate alone can retire the last suppressed match.
/// Enabling the built-in must recover the stale directive without repeating its target predicate.
#[test]
fn enabling_stale_diagnostics_checks_the_existing_matches() {
    let old = Rules::compile(&[INITIAL], |_, l| l).unwrap();
    let file = RuleFile {
        name: "changed",
        bytes: b"v1 workspace::a attribute allow without(reason) => Explain.",
    };
    let quiet = Rules::compile(&[file], |name, level| {
        if name == UNFULFILLED_EXPECTATION {
            Level::Allow
        } else {
            level
        }
    })
    .unwrap();
    let report = Rules::compile(&[file], |_, l| l).unwrap();
    let tree = parse(
        b"#[cfg_attr(any(), expect(workspace::a, reason = \"test\"))]\n#[allow(unused, reason = \"ok\")] fn f() {}",
        Edition::E2024,
    );
    let saved = old.check_file(&tree, Limits::default()).unwrap();
    assert_eq!(saved.findings(), []);
    let silent = quiet.recheck(&saved, Limits::default()).unwrap();
    assert_eq!(silent.work().predicates, 1);
    assert_eq!(silent.findings(), []);
    let active = report.recheck(&silent, Limits::default()).unwrap();
    assert_eq!(active.findings(), report.check(&tree, Limits::default()).unwrap());
    assert_eq!(
        active
            .findings()
            .iter()
            .map(|f| (f.expected_rule, f.range.clone()))
            .collect::<Vec<_>>(),
        [(Some("workspace::a"), 0..57)]
    );
    assert_eq!(active.work().predicates, 0);
    let hidden = quiet.recheck(&active, Limits::default()).unwrap();
    assert_eq!(hidden.work(), Work::default());
    assert_eq!(hidden.findings(), []);
}

/// A disabled target has no findings, but a later policy must still validate its directive.
/// Turning every rule off skips the source. Its empty result cannot prove coverage when rules return.
#[test]
fn inactive_targets_cannot_prove_external_module_coverage() {
    let tree = parse(
        b"#![cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nmod child;",
        Edition::E2024,
    );
    let dormant = Rules::compile(&[INITIAL], |name, level| match name {
        "workspace::a" => Level::Allow,
        _ => level,
    })
    .unwrap();
    let active = Rules::compile(&[INITIAL], |_, level| level).unwrap();
    let removed = Rules::compile(&[], |_, level| level).unwrap();
    let off = Rules::compile(&[INITIAL], |_, _| Level::Allow).unwrap();
    let saved = dormant.check_file(&tree, Limits::default()).unwrap();
    assert_eq!(saved.findings(), []);
    let empty = off.recheck(&saved, Limits { work: 0, findings: 0 }).unwrap();
    assert_eq!(empty.work(), Work::default());
    for prior in [&saved, &empty] {
        assert_eq!(
            removed.recheck(prior, Limits::default()).unwrap_err(),
            CheckError::UnknownExpectation(0..58)
        );
        assert_eq!(
            active.recheck(prior, Limits::default()).unwrap_err(),
            CheckError::ExternalModule(59..69)
        );
    }
}
