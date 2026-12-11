//! Validate author examples on complete results from the public lint evaluator.

use std::slice;

use rsc_lint::{ExampleError, Level, Limits, Origin, RuleFile, Rules, UNFULFILLED_EXPECTATION};
use rsc_syntax::{Edition, parse};

const ALLOW: &str = "workspace::handwritten_allow";
const REASON: &str = "workspace::expect_reason";
const POLICY: RuleFile<'static> = RuleFile {
    name: "repository.rules",
    bytes: include_bytes!("fixtures/repository.rules"),
};

/// A negative example needs a real, enabled rule. A typo or a disabled policy must not pass silently.
/// The same result can check another rule without treating its findings as failures of this example.
#[test]
fn a_negative_example_requires_an_enabled_rule() {
    let tree = parse(b"// #[allow(unused)]\n#[expect(unused)] fn f() {}", Edition::E2024);
    let rules = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let checked = rules.check_file(&tree, Limits::default()).unwrap();
    assert_eq!(checked.verify_example(ALLOW, &[]), Ok(()));
    assert_eq!(checked.verify_example(REASON, slice::from_ref(&(20..37))), Ok(()));
    let typo = "workspace::handwritten_alow";
    assert_eq!(checked.verify_example(typo, &[]), Err(ExampleError::UnknownRule(typo)));

    let off = Rules::compile(&[POLICY], |_, _| Level::Allow).unwrap();
    let disabled = off.recheck(&checked, Limits { work: 0, findings: 0 }).unwrap();
    let Err(ExampleError::Disabled(rule)) = disabled.verify_example(ALLOW, &[]) else {
        panic!("a disabled rule cannot prove a negative example");
    };
    assert_eq!(rule.name, ALLOW);
    assert_eq!(
        rule.origin,
        Origin::Workspace {
            file: "repository.rules",
            range: 3..31
        }
    );
}

/// Compare all physical ranges in order. An early return after the first match hides moved or extra findings.
/// A later policy can remove a match while the original result remains correct for its own rule.
#[test]
fn the_first_difference_identifies_the_rule_and_both_ranges() {
    let tree = parse(
        b"#[allow(unused)] fn a() {}\n#[allow(unused, reason = \"ok\")] fn b() {}",
        Edition::E2024,
    );
    let original = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let file = RuleFile {
        name: "revised.rules",
        bytes: b"v1 workspace::handwritten_allow attribute allow without(reason) => Explain.",
    };
    let changed = Rules::compile(&[file], |_, _| Level::Deny).unwrap();
    let old = original.check_file(&tree, Limits::default()).unwrap();
    let new = changed.recheck(&old, Limits::default()).unwrap();
    let both = [0..16, 27..58];
    assert_eq!(old.verify_example(ALLOW, &both), Ok(()));
    assert_eq!(new.verify_example(ALLOW, &both[..1]), Ok(()));
    for (answer, spans, wanted, observed, file) in [
        (&old, &both[..1], None, Some(27..58), "repository.rules"),
        (
            &old,
            &[0..16, 27..57][..],
            Some(27..57),
            Some(27..58),
            "repository.rules",
        ),
        (&new, &both[..], Some(27..58), None, "revised.rules"),
    ] {
        let Err(ExampleError::Mismatch { rule, expected, actual }) = answer.verify_example(ALLOW, spans) else {
            panic!("a changed example must identify the first difference");
        };
        assert_eq!(rule.name, ALLOW);
        assert_eq!(expected, wanted);
        assert_eq!(actual.map(|f| f.range.clone()), observed);
        assert_eq!(rule.origin, Origin::Workspace { file, range: 3..31 });
    }
}

/// An obsolete suppression must fail the target's example even if the author expects zero findings.
/// The diagnostic belongs to that target alone. A fulfilled suppression produces no such error.
#[test]
fn stale_directives_cannot_prove_a_negative_example() {
    let marker = "#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = \"case\"))]";
    let source = format!("{marker}\n#[allow(dead_code)] fn f() {{}}");
    let original = parse(source.as_bytes(), Edition::E2024);
    let edited = format!("{marker}\nfn f() {{}}");
    let tree = parse(edited.as_bytes(), Edition::E2024);
    let rules = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let checked = rules.check_file(&original, Limits::default()).unwrap();
    assert_eq!(checked.verify_example(ALLOW, &[]), Ok(()));
    let stale = checked.update(&tree, Limits::default()).unwrap();
    assert_eq!(stale.verify_example(REASON, &[]), Ok(()));
    for expected in [&[][..], slice::from_ref(&(0..73))] {
        let Err(ExampleError::Mismatch { actual: Some(f), .. }) = stale.verify_example(ALLOW, expected) else {
            panic!("a stale directive cannot substitute for the expected rule");
        };
        assert_eq!(
            (f.rule, f.expected_rule, f.range.clone()),
            (UNFULFILLED_EXPECTATION, Some(ALLOW), 0..73)
        );
    }
}
