//! Revision isolation and equivalence to a clean evaluation through the public library.

use rsc_lint::{CheckError, Level, Limits, RuleFile, RuleLimit, Rules, Work};
use rsc_syntax::{Edition, parse};

const POLICY: RuleFile<'static> = RuleFile {
    name: "team",
    bytes: include_bytes!("fixtures/repository.rules"),
};

/// An edit moves each retained finding to its new byte range. Deleted items leave no findings.
/// A middle edit must keep equal siblings and report exactly the clean result.
#[test]
fn edits_reuse_equal_items_and_relocate_findings() {
    let rules = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let src = b"#[allow(dead_code)] fn a() {}\n#[allow(dead_code)] fn b() {}\n";
    let first = parse(src, Edition::E2024);
    let saved = rules.check_file(&first, Limits::default()).unwrap();
    for (src, visited, predicates, reused, spans) in [
        (
            &b"fn inserted() {}\n#[allow(dead_code)] fn a() {}\n#[allow(dead_code)] fn b() {}\n"[..],
            1,
            0,
            2,
            &[(17, 36), (47, 66)][..],
        ),
        (
            b"// moved\n#[allow(dead_code)] fn a() {}\n#[expect(dead_code)] fn b() {}\n",
            1,
            1,
            1,
            &[(9, 28), (39, 59)],
        ),
        (b"#[allow(dead_code)] fn b() {}\n", 0, 0, 1, &[(0, 19)]),
        (b"", 0, 0, 0, &[]),
    ] {
        let next = parse(src, Edition::E2024);
        let updated = saved.update(&next, Limits::default()).unwrap();
        assert_eq!(updated.findings(), rules.check(&next, Limits::default()).unwrap());
        assert_eq!(
            updated
                .findings()
                .iter()
                .map(|f| (f.range.start, f.range.end))
                .collect::<Vec<_>>(),
            spans
        );
        assert_eq!(
            updated.work(),
            Work {
                visited_items: visited,
                predicates,
                reused_items: reused
            }
        );
    }
}

/// Ten readers share a saved result. A private editor buffer and another policy must give independent answers.
/// A cache hit must enforce the caller's output limit even with zero work available.
#[test]
fn concurrent_readers_keep_their_revision_and_policy() {
    let rules = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let tree = parse("/*🦀*/ #[allow(dead_code)] fn f() {}\n".as_bytes(), Edition::E2024);
    let saved = rules.check_file(&tree, Limits::default()).unwrap();
    let bounded = Limits { work: 0, findings: 1 };
    std::thread::scope(|scope| {
        for _ in 0..10 {
            scope.spawn(|| {
                let shared = saved.update(&tree, bounded).unwrap();
                assert_eq!(shared.work(), Work::default());
                assert!(std::ptr::eq(shared.findings(), saved.findings()));
                assert_eq!(shared.findings()[0].range, 9..28);
            });
        }
        let changed = parse("/*🦀*/ fn f() {}\n".as_bytes(), Edition::E2024);
        assert_eq!(saved.update(&changed, Limits::default()).unwrap().findings(), []);
        let off = Rules::compile(&[POLICY], |_, _| Level::Allow).unwrap();
        assert_eq!(off.check_file(&tree, bounded).unwrap().findings(), []);
    });
    let err = saved.update(&tree, Limits { work: 0, findings: 0 }).unwrap_err();
    assert!(
        matches!(err, CheckError::RuleLimit { limit: RuleLimit::Findings, rule: "workspace::handwritten_allow", range, .. } if range == (9..28))
    );
}

/// File-wide expectations can change the answer for an untouched item. An edition or a new parse error can also invalidate a result.
#[test]
fn changes_in_file_context_require_clean_answers() {
    let rules = Rules::compile(
        &[RuleFile {
            name: "team",
            bytes: b"v1 workspace::a attribute allow => Review.",
        }],
        |_, l| l,
    )
    .unwrap();
    let old = parse(
        b"#![cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\n#[allow(dead_code)] fn a() {}\n",
        Edition::E2024,
    );
    let prior = rules.check_file(&old, Limits::default()).unwrap();
    assert_eq!(prior.findings(), []);
    for (src, expected, id) in [
        (
            &b"#![cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nfn a() {}\n"[..],
            0..58,
            rsc_lint::UNFULFILLED_EXPECTATION,
        ),
        (b"#[allow(dead_code)] fn a() {}\n", 0..19, "workspace::a"),
    ] {
        let tree = parse(src, Edition::E2024);
        let update = prior.update(&tree, Limits::default()).unwrap();
        assert_eq!(update.findings(), rules.check(&tree, Limits::default()).unwrap());
        assert_eq!(
            update
                .findings()
                .iter()
                .map(|f| (f.rule, f.range.clone()))
                .collect::<Vec<_>>(),
            [(id, expected)]
        );
    }
    let old = parse(b"fn try() {}", Edition::E2015);
    let prior = rules.check_file(&old, Limits::default()).unwrap();
    for (src, edition) in [
        (&b"fn try() {}"[..], Edition::E2024),
        (b"/* fn try() {}", Edition::E2015),
    ] {
        let tree = parse(src, edition);
        let clean = rules.check(&tree, Limits::default()).unwrap_err();
        assert!(matches!(clean, CheckError::Syntax(_)));
        assert_eq!(prior.update(&tree, Limits::default()).unwrap_err(), clean);
    }
}
