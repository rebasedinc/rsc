//! Revision isolation and equivalence to a clean evaluation through the public library.

use std::ops::Range;

use rsc_lint::{CheckError, Finding, Level, Limits, RuleFile, RuleLimit, Rules, Work};
use rsc_syntax::{Edition, Error, OwnedRevision, ParseDiagnostic, ParseError, parse, parse_expression};

const POLICY: RuleFile<'static> = RuleFile {
    name: "team",
    bytes: include_bytes!("fixtures/repository.rules"),
};

const RULE: RuleFile<'static> = RuleFile {
    name: "team",
    bytes: b"v1 workspace::a attribute allow => Review.",
};

fn locations<'a>(rows: &[Finding<'a>]) -> Vec<(&'a str, Range<usize>)> {
    rows.iter().map(|f| (f.rule, f.range.clone())).collect()
}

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
    let revision = OwnedRevision::new("/*🦀*/ #[allow(dead_code)] fn f() {}\n".into(), Edition::E2024);
    let tree = revision.tree();
    let saved = rules.check_file(&tree, Limits::default()).unwrap();
    let bounded = Limits { work: 0, findings: 1 };
    std::thread::scope(|scope| {
        for _ in 0..10 {
            let reader = revision.clone();
            let saved = &saved;
            scope.spawn(move || {
                let view = reader.tree();
                let shared = saved.update(&view, bounded).unwrap();
                assert_eq!(shared.work(), Work::default());
                assert!(std::ptr::eq(shared.findings(), saved.findings()));
                assert_eq!(shared.findings()[0].range, 9..28);
            });
        }
        let changed = revision.update("/*🦀*/ fn f() {}\n".into());
        assert_eq!(saved.update(&changed.tree(), Limits::default()).unwrap().findings(), []);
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
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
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
        assert_eq!(locations(update.findings()), [(id, expected)]);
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

/// An include can switch between an expression and a list of items without a byte change.
/// Reusing the earlier verdict hides the syntax error in the new context.
#[test]
fn changing_the_grammar_invalidates_equal_bytes() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let limits = Limits::default();
    let items = |s: &'static [u8]| parse(s, Edition::E2024);
    let expr = |s: &'static [u8]| parse_expression(s, Edition::E2024);
    for (old, new, what) in [
        (expr(b"42"), items(b"42"), "item"),
        (items(b"fn f() {}"), expr(b"fn f() {}"), "expression"),
    ] {
        let expected = CheckError::Syntax(ParseDiagnostic {
            reason: ParseError::Expected(what),
            range: 0..2,
        });
        let file = rules.check_file(&old, limits).unwrap();
        let module = rules.module_revision(&old, limits.work).unwrap();
        assert_eq!(file.update(&new, limits).unwrap_err(), expected);
        assert_eq!(module.update(&new, limits.work).unwrap_err(), expected);
    }
}

/// A grammar error can hide an unmatched delimiter or a damaged token later in an edited file.
/// Fresh and retained checks must report the same blocking error and keep source order for ties.
#[test]
fn blocking_syntax_error_after_an_edit() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let limits = Limits::default();
    let original = parse(b"fn f() {}", Edition::E2024);
    let file = rules.check_file(&original, limits).unwrap();
    let module = rules.module_revision(&original, limits.work).unwrap();
    for (source, reason, range) in [
        (b"fn f(){ let x = ; m!([}".as_slice(), ParseError::Delimiter, 21..22),
        (b"fn f(){ foo(;foo(; }", ParseError::Delimiter, 16..17),
        (
            br#"fn f(){ m!([); let y = "\q"; }"#,
            ParseError::Lexical(Error::InvalidEscape),
            25..26,
        ),
        (
            br#"fn f(){ let x = ; m!("\q", "\z"); }"#,
            ParseError::Lexical(Error::InvalidEscape),
            23..24,
        ),
        (
            b"fn f(){ let y = \"\\q\"; } // \xff",
            ParseError::Lexical(Error::InvalidUtf8),
            27..28,
        ),
        (
            "fn 🦀() { let x = ; }".as_bytes(),
            ParseError::Expected("expression"),
            20..21,
        ),
    ] {
        let tree = parse(source, Edition::E2024);
        let expected = CheckError::Syntax(ParseDiagnostic { reason, range });
        assert_eq!(rules.check(&tree, limits).unwrap_err(), expected);
        assert_eq!(file.update(&tree, limits).unwrap_err(), expected);
        assert_eq!(module.update(&tree, limits.work).unwrap_err(), expected);
    }
}

/// Rust delays missing item types and numeric lifetimes. A stray closer precedes recovered openers.
/// The editor still needs the earlier diagnostic when a fresh or retained lint check selects the later one.
#[test]
fn deferred_diagnostics_keep_editor_order() {
    let rules = Rules::compile(&[RULE], |_, l| l).unwrap();
    let limits = Limits::default();
    let original = parse(b"fn f() {}", Edition::E2024);
    let file = rules.check_file(&original, limits).unwrap();
    let module = rules.module_revision(&original, limits.work).unwrap();
    for (source, first, selected) in [
        ("const A = 0; struct S<_> {}", 7..7, 22..23),
        ("static A: = 0; const B = ;", 9..9, 25..26),
        ("m!('12); fn f(,) {}", 4..5, 14..15),
        ("m!('1 + 1');", 3..5, 9..12),
        ("fn f(){m!([)]);}", 10..11, 13..14),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, first, "{source}");
        let error = rules.check(&tree, limits).unwrap_err();
        let CheckError::Syntax(ref d) = error else {
            panic!("{source}")
        };
        assert_eq!(d.range, selected, "{source}");
        assert!(tree.diagnostics().contains(d));
        assert_eq!(file.update(&tree, limits).unwrap_err(), error);
        assert_eq!(module.update(&tree, limits.work).unwrap_err(), error);
    }
}

/// A later parser limit makes recovery incomplete even when an earlier escape already rejects the file.
/// A caller with too little work must receive the budget error before diagnostic selection.
#[test]
fn blocking_syntax_error_respects_limits() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let source = format!(
        r#"fn f(){{ let s = "\q"; {}x{} }}"#,
        "call(|p| {".repeat(128),
        "})".repeat(128)
    );
    let tree = parse(source.as_bytes(), Edition::E2024);
    let diagnostics = tree.diagnostics();
    assert_eq!(diagnostics[0].reason, ParseError::Lexical(Error::InvalidEscape));
    let limit = diagnostics.iter().find(|d| d.reason == ParseError::DepthLimit).unwrap();
    let mut budget = Limits {
        work: diagnostics.len(),
        findings: 0,
    };
    assert_eq!(rules.check(&tree, budget), Err(CheckError::Syntax(limit.clone())));
    budget.work -= 1;
    assert_eq!(rules.check(&tree, budget), Err(CheckError::Work(0..source.len())));
}

/// Editing one method must skip its unchanged siblings and other nested items.
/// Reusing an entire changed module loses the new finding. Rechecking the whole module repeats unrelated work.
#[test]
fn nested_edits_visit_only_changed_items() {
    let rules = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let original = b"mod m { impl T { #[allow(dead_code)] fn a() {} #[allow(dead_code)] fn b() {} } fn c() {} }";
    let edited =
        b"mod m { impl T { fn new() {} #[allow(dead_code)] fn a() {} #[allow(dead_code)] fn b() {} } fn c() {} }";
    let changed =
        b"mod m { impl T { fn new() {} #[expect(unused)] fn a() {} #[allow(dead_code)] fn b() {} } fn c() {} }";
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let first = parse(original, edition);
        let next = parse(edited, edition);
        let last = parse(changed, edition);
        let saved = rules.check_file(&first, Limits::default()).unwrap();
        let inserted = saved.update(&next, Limits::default()).unwrap();
        assert_eq!(inserted.findings(), rules.check(&next, Limits::default()).unwrap());
        assert_eq!(
            locations(inserted.findings()),
            [
                ("workspace::handwritten_allow", 29..48),
                ("workspace::handwritten_allow", 59..78)
            ]
        );
        assert_eq!(
            inserted.work(),
            Work {
                visited_items: 3,
                predicates: 0,
                reused_items: 3
            }
        );
        let updated = inserted.update(&last, Limits::default()).unwrap();
        assert_eq!(updated.findings(), rules.check(&last, Limits::default()).unwrap());
        assert_eq!(
            locations(updated.findings()),
            [
                ("workspace::expect_reason", 29..46),
                ("workspace::handwritten_allow", 57..76),
            ]
        );
        assert_eq!(
            updated.work(),
            Work {
                visited_items: 3,
                predicates: 1,
                reused_items: 3
            }
        );
    }
}

/// Reused matches must fulfill the nearest expectation, even after moving the item.
/// Removing a file expectation must reveal only the matches that it suppressed.
#[test]
fn reused_matches_follow_the_current_scope() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let outer = "#![cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\n";
    let inner = "#[cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\n";
    let sibling = "#[allow(dead_code)] fn b() {}";
    let local = format!("{inner}mod sub {{ #[allow(dead_code)] fn a() {{}} }}");
    let plain = format!("mod m {{ {local} {sibling} }}");
    let both = format!("{outer}{plain}");
    let shifted = format!("{outer}mod m {{ fn new() {{}} {local} {sibling} }}");
    let removed = format!("{outer}mod m {{ fn new() {{}} {local} }}");
    let exposed = format!("mod m {{ fn new() {{}} {local} {sibling} }}");
    let initial = parse(plain.as_bytes(), Edition::E2024);
    let scoped = parse(both.as_bytes(), Edition::E2024);
    let moved = parse(shifted.as_bytes(), Edition::E2024);
    let one = parse(removed.as_bytes(), Edition::E2024);
    let visible = parse(exposed.as_bytes(), Edition::E2024);
    let saved = rules.check_file(&initial, Limits::default()).unwrap();
    let scoped_result = saved.update(&scoped, Limits::default()).unwrap();
    assert_eq!(scoped_result.findings(), []);
    assert_eq!(scoped_result.work().predicates, 0);
    let moved_result = scoped_result.update(&moved, Limits::default()).unwrap();
    assert_eq!(moved_result.findings(), []);
    assert_eq!(moved_result.work().predicates, 0);
    let stale = moved_result.update(&one, Limits::default()).unwrap();
    assert_eq!(stale.findings(), rules.check(&one, Limits::default()).unwrap());
    assert_eq!(
        stale
            .findings()
            .iter()
            .map(|f| (f.range.clone(), f.expected_rule))
            .collect::<Vec<_>>(),
        [(0..58, Some("workspace::a"))]
    );
    assert_eq!(stale.work().predicates, 0);
    let restored = moved_result.update(&visible, Limits::default()).unwrap();
    assert_eq!(restored.findings(), rules.check(&visible, Limits::default()).unwrap());
    assert_eq!(locations(restored.findings()), [("workspace::a", 120..139)]);
    assert_eq!(restored.work().predicates, 0);
}

/// A new expectation can reach a previously independent external module.
/// A failed update must leave the earlier revision available to other readers.
#[test]
fn reused_modules_still_require_their_sources() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let initial = parse(b"mod m { mod child; }", Edition::E2024);
    let next = parse(
        b"#![cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nmod m { mod child; }",
        Edition::E2024,
    );
    let saved = rules.check_file(&initial, Limits::default()).unwrap();
    assert_eq!(
        saved.update(&next, Limits::default()).unwrap_err(),
        CheckError::ExternalModule(67..77)
    );
    assert_eq!(saved.findings(), []);
}

/// Lifting an expectation must apply the output limit in the same order as a clean check.
/// Processing all hidden matches first would blame the earlier, already visible attribute.
#[test]
fn exposed_matches_keep_their_output_order() {
    let rules = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let initial = parse(
        b"#![cfg_attr(any(), expect(workspace::handwritten_allow, reason = \"case\"))]\n#[expect(unused)] #[allow(dead_code)] fn f() {}",
        Edition::E2024,
    );
    let next = parse(b"#[expect(unused)] #[allow(dead_code)] fn f() {}", Edition::E2024);
    let limits = Limits {
        findings: 1,
        ..Limits::default()
    };
    let saved = rules.check_file(&initial, limits).unwrap();
    let err = rules.check(&next, limits).unwrap_err();
    assert!(
        matches!(&err, CheckError::RuleLimit { limit: RuleLimit::Findings, rule: "workspace::handwritten_allow", range, .. } if *range == (18..37))
    );
    assert_eq!(saved.update(&next, limits).unwrap_err(), err);
}

/// A file with no trailing newline can end at the same offset as its last item.
/// Only the item's own stale expectation moves when the enclosing expectation disappears.
#[test]
fn a_shared_end_offset_does_not_transfer_a_file_diagnostic() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let initial = parse(
        b"#![cfg_attr(any(), expect(workspace::a, reason = \"file\"))]\n#[cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nfn a() {}",
        Edition::E2024,
    );
    let next = parse(
        b"#[cfg_attr(any(), expect(workspace::a, reason = \"case\"))]\nfn a() {}",
        Edition::E2024,
    );
    let saved = rules.check_file(&initial, Limits::default()).unwrap();
    let updated = saved.update(&next, Limits::default()).unwrap();
    assert_eq!(updated.findings(), rules.check(&next, Limits::default()).unwrap());
    assert_eq!(
        locations(updated.findings()),
        [(rsc_lint::UNFULFILLED_EXPECTATION, 0..57)]
    );
    assert_eq!(updated.work().reused_items, 1);
}

/// A stricter limit must identify the same excess finding on a cache hit and a clean check.
/// The stale file expectation sorts first for display but runs after the item.
#[test]
fn cached_limits_follow_evaluation_order() {
    let rules = Rules::compile(&[POLICY], |_, level| level).unwrap();
    let tree = parse(
        b"#![cfg_attr(any(), expect(workspace::handwritten_allow, reason = \"case\"))]\n#[expect(unused)] fn f() {}",
        Edition::E2024,
    );
    let saved = rules.check_file(&tree, Limits::default()).unwrap();
    let err = rules
        .check(
            &tree,
            Limits {
                findings: 1,
                ..Limits::default()
            },
        )
        .unwrap_err();
    assert!(matches!(&err, CheckError::RuleLimit {
        limit: RuleLimit::Findings, rule: rsc_lint::UNFULFILLED_EXPECTATION, range, ..
    } if *range == (0..74)));
    assert_eq!(saved.update(&tree, Limits { work: 0, findings: 1 }).unwrap_err(), err);
}
