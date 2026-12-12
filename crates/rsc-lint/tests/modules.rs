//! Scope and coverage checks for prepared module trees.

use rsc_lint::{
    CheckError, Level, Limits, LinkProblem, ModuleError, Origin, PreparedModule, RuleFile, RuleLimit, Rules,
    UNFULFILLED_EXPECTATION, Work,
};
use rsc_syntax::{Edition, parse};

const RULE: RuleFile<'static> = RuleFile {
    name: "team",
    bytes: b"v1 workspace::a attribute allow => A.",
};
const MARKER: &str = "#[cfg_attr(any(), expect(workspace::a, reason = \"case\"))]";

fn prepare<'p>(rules: &'p Rules<'static>, src: &str) -> PreparedModule<'p, 'static> {
    let tree = parse(src.as_bytes(), Edition::E2024);
    rules
        .prepare_module(&tree, Limits::default().work)
        .expect("valid module fixture")
}

/// A declaration covers its own child only. Identical source in a sibling must keep its own finding.
/// Replacing just the child must move the stale diagnostic back to the declaration's file.
#[test]
fn a_parent_expectation_follows_only_its_child() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let parent = prepare(&rules, &format!("{MARKER}\nmod one;\nmod two;"));
    let hit = prepare(&rules, "#[allow(unused)] fn f() {}");
    let empty = prepare(&rules, "fn f() {}");
    assert_eq!(hit.work().predicates, 1);
    for (first, stale) in [(&hit, false), (&empty, true), (&hit, false)] {
        let result = parent
            .check(4, Limits::default(), |id, range| match (id, range.start, range.end) {
                (4, 0, 66) => Some((8, first)),
                (4, 67, 75) => Some((2, &hit)),
                _ => None,
            })
            .unwrap();
        assert_eq!(result.keys().copied().collect::<Vec<_>>(), [2, 4, 8]);
        assert_eq!(result[&8], []);
        assert_eq!(
            result[&2].iter().map(|f| (f.rule, f.range.clone())).collect::<Vec<_>>(),
            [("workspace::a", 0..16)]
        );
        let rows: Vec<_> = result[&4]
            .iter()
            .map(|f| (f.rule, f.expected_rule, f.range.clone()))
            .collect();
        if stale {
            assert_eq!(rows, [(UNFULFILLED_EXPECTATION, Some("workspace::a"), 0..57)]);
        } else {
            assert_eq!(rows, []);
        }
    }
}

/// A child can have the same scope offsets as its parent. The nearest directive owns the match.
/// An offset in a longer grandchild cannot close either ancestor's scope.
#[test]
fn offsets_and_scope_owners_are_local_to_each_file() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let parent = prepare(&rules, &format!("{MARKER}\nmod x;"));
    let child = prepare(&rules, &format!("{MARKER}\nmod y;"));
    let leaf = prepare(&rules, &format!("{}#[allow(unused)] fn g() {{}}", " ".repeat(80)));
    let tree = parent
        .check(0, Limits { work: 5, findings: 1 }, |id, range| {
            assert_eq!(range, 0..64);
            match id {
                0 => Some((1, &child)),
                1 => Some((2, &leaf)),
                _ => None,
            }
        })
        .unwrap();
    assert_eq!(tree[&2], []);
    assert_eq!(tree[&1], []);
    assert_eq!(
        tree[&0]
            .iter()
            .map(|f| (f.rule, f.expected_rule, f.range.clone()))
            .collect::<Vec<_>>(),
        [(UNFULFILLED_EXPECTATION, Some("workspace::a"), 0..57)]
    );
}

/// Resolve links by declaration, including path attributes and visibility. A missing file, a cycle,
/// or a child from a different policy or edition must not validate a partial graph.
#[test]
fn incomplete_links_identify_the_parent_and_declaration() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let root = prepare(&rules, &format!("{MARKER}\n#[path = \"other.rs\"] pub mod child;"));
    let old = Rules::compile(&[RULE], |_, _| Level::Deny).unwrap();
    let other = prepare(&old, "fn a() {}");
    let earlier = rules.prepare_module(&parse(b"fn a() {}", Edition::E2021), 100).unwrap();
    for (link, problem) in [
        (None, LinkProblem::Missing),
        (Some((0, &root)), LinkProblem::Repeated(0)),
        (Some((1, &other)), LinkProblem::Policy),
        (Some((1, &earlier)), LinkProblem::Edition),
    ] {
        assert_eq!(
            root.check(0, Limits::default(), |_, _| link),
            Err(ModuleError::Link {
                parent: 0,
                range: 0..93,
                problem
            })
        );
    }
    let nested = prepare(&rules, "mod next;");
    assert_eq!(
        root.check(0, Limits::default(), |parent, _| (parent == 0).then_some((4, &nested))),
        Err(ModuleError::Link {
            parent: 4,
            range: 0..9,
            problem: LinkProblem::Missing
        })
    );
}

/// Output and replay budgets apply to the whole tree. The declaration precedes its child and the following sibling.
/// A per-file limit would miss the first excess finding or assign it to the wrong module.
#[test]
fn limits_follow_module_evaluation_order() {
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    let root = prepare(&rules, "#[allow(unused)] mod first;\n#[allow(unused)] fn f() {}");
    let child = prepare(&rules, "#[allow(dead_code)] fn g() {}");
    for (findings, module, range) in [(0, 7, 0..16), (1, 5, 0..19), (2, 7, 28..44)] {
        assert_eq!(
            root.check(7, Limits { work: 4, findings }, |_, _| Some((5, &child))),
            Err(ModuleError::Check {
                module,
                error: CheckError::RuleLimit {
                    limit: RuleLimit::Findings,
                    rule: "workspace::a",
                    origin: Origin::Workspace {
                        file: "team",
                        range: 3..15
                    },
                    range,
                }
            })
        );
    }
    assert_eq!(
        root.check(7, Limits { work: 2, findings: 3 }, |_, _| Some((5, &child))),
        Err(ModuleError::Check {
            module: 5,
            error: CheckError::Work(0..19)
        })
    );
    let result = root
        .check(7, Limits { work: 4, findings: 3 }, |_, _| Some((5, &child)))
        .unwrap();
    assert_eq!(
        result[&7].iter().map(|f| f.range.clone()).collect::<Vec<_>>(),
        [0..16, 28..44]
    );
    assert_eq!(result[&5][0].range, 0..19);
}

/// A disabled policy needs neither syntax work nor module links. With active rules, a duplicate
/// expectation in a child must refer to that child and its second directive.
#[test]
fn disabled_and_invalid_scopes_cannot_cross_modules() {
    let off = Rules::compile(&[RULE], |_, _| Level::Allow).unwrap();
    let source = parse(b"mod child;", Edition::E2024);
    let root = off.prepare_module(&source, 0).unwrap();
    assert_eq!(root.work(), Work::default());
    let result = root.check(0, Limits { work: 0, findings: 0 }, |_, _| None).unwrap();
    assert_eq!(result[&0], []);
    let rules = Rules::compile(&[RULE], |_, level| level).unwrap();
    assert_eq!(rules.prepare_module(&source, 0).unwrap_err(), CheckError::Work(0..10));
    let root = rules.prepare_module(&source, 100).unwrap();
    let child = prepare(&rules, &format!("{MARKER}\n{MARKER}\nfn f() {{}}"));
    assert_eq!(
        root.check(0, Limits::default(), |_, _| Some((9, &child))),
        Err(ModuleError::Check {
            module: 9,
            error: CheckError::DuplicateExpectation(58..115)
        })
    );
}

/// An inner directive in the first child can shadow a file expectation. The second child must
/// restore the parent as owner. Hidden matches must not consume the output budget.
#[test]
fn a_file_expectation_resumes_after_a_shadowing_child() {
    let policy = RuleFile {
        name: "both",
        bytes: b"v1 workspace::a attribute allow => A.\nv1 workspace::b attribute allow => B.",
    };
    let rules = Rules::compile(&[policy], |_, level| level).unwrap();
    let root = prepare(
        &rules,
        "#![cfg_attr(any(), expect(workspace::a, reason = \"root\"))]\nmod first;\nmod second;",
    );
    let first = prepare(&rules, &format!("{MARKER}\n#[allow(dead_code)] fn f() {{}}"));
    let second = prepare(&rules, "#[allow(unused)] fn g() {}");
    let result = root
        .check(7, Limits { work: 8, findings: 2 }, |parent, range| {
            match (parent, range.start, range.end) {
                (7, 59, 69) => Some((4, &first)),
                (7, 70, 81) => Some((9, &second)),
                _ => None,
            }
        })
        .unwrap();
    assert_eq!(result[&7], []);
    for (id, range) in [(4, 58..77), (9, 0..16)] {
        assert_eq!(
            result[&id]
                .iter()
                .map(|f| (f.rule, f.range.clone()))
                .collect::<Vec<_>>(),
            [("workspace::b", range)]
        );
    }
}

/// Adding a temporary rule must find attributes outside the first selection after the trees have gone away.
/// A changed predicate must honor its new level and the original declaration's scope in every edition.
#[test]
fn temporary_rules_use_the_same_links_and_source_revisions() {
    let old = Rules::compile(&[RULE], |_, level| level).unwrap();
    let file = RuleFile {
        name: "temporary",
        bytes: b"v1 workspace::why attribute expect without(reason) => Explain.\nv1 workspace::a attribute expect => Review.",
    };
    let next = Rules::compile(&[file], |_, _| Level::Deny).unwrap();
    let limits = Limits::default();
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let root_source = format!("{MARKER}\nmod one;\nmod two;");
        let sources = [
            root_source.as_str(),
            "mod leaf;",
            "#[expect(clippy::identity_op)] fn f() { unresolved(); }",
            "#[expect(clippy::identity_op, reason = \"ok\")] #[r#expect(clippy::identity_op)] fn g() {}",
        ];
        let prepare = |text: &str| {
            old.prepare_module(&parse(text.as_bytes(), edition), limits.work)
                .unwrap()
        };
        let [root, one, leaf, two] = sources.map(prepare);
        let mut calls = Vec::new();
        let saved = root
            .check_linked(4, limits, |parent, range| {
                calls.push((parent, range.clone()));
                match (parent, range.start) {
                    (4, 0) => Some((8, &one)),
                    (8, 0) => Some((9, &leaf)),
                    (4, 67) => Some((2, &two)),
                    _ => None,
                }
            })
            .unwrap();
        assert_eq!(calls, [(4, 0..66), (8, 0..9), (4, 67..75)]);
        let original = &saved.findings()[&4];
        assert_eq!(
            original.iter().map(|f| (f.rule, f.range.clone())).collect::<Vec<_>>(),
            [(UNFULFILLED_EXPECTATION, 0..57)]
        );
        let current = saved.recheck(&next, limits).unwrap();
        assert_eq!(current[&4], []);
        assert_eq!(current[&8], []);
        assert_eq!(
            current[&9]
                .iter()
                .map(|f| (f.rule, f.range.clone()))
                .collect::<Vec<_>>(),
            [("workspace::why", 0..30)]
        );
        assert_eq!(
            current[&2]
                .iter()
                .map(|f| (f.rule, f.message, f.level, f.range.clone()))
                .collect::<Vec<_>>(),
            [
                ("workspace::a", "Review.", Level::Deny, 0..45),
                ("workspace::a", "Review.", Level::Deny, 46..78),
                ("workspace::why", "Explain.", Level::Deny, 46..78)
            ]
        );
        let repeat = saved.recheck(&old, Limits { work: 0, findings: 1 }).unwrap();
        assert!(std::ptr::eq(repeat.as_ref(), saved.findings()));
        assert!(matches!(
            saved.recheck(&old, Limits {work: 100, findings: 0}),
            Err(ModuleError::Check {module: 4, error: CheckError::RuleLimit {
                rule: UNFULFILLED_EXPECTATION, limit: RuleLimit::Findings, range, ..
            }}) if range == (0..57)
        ));
    }
}

/// Disabled targets still belong to the captured source. Removing or forbidding them must fail in the child.
/// Re-enabling the targets must restore duplicate checks before returning any report.
#[test]
fn changing_policy_revalidates_inactive_directives() {
    let old = Rules::compile(
        &[RULE],
        |name, level| if name == "workspace::a" { Level::Allow } else { level },
    )
    .unwrap();
    let root = prepare(&old, "mod child;");
    let child = prepare(&old, &format!("{MARKER}\n{MARKER}\nfn f() {{}}"));
    let limits = Limits::default();
    let saved = root.check_linked(1, limits, |_, _| Some((7, &child))).unwrap();
    let missing = Rules::compile(&[], |_, level| level).unwrap();
    let forbid = Rules::compile(&[RULE], |_, _| Level::Forbid).unwrap();
    let enabled = Rules::compile(&[RULE], |_, level| level).unwrap();
    for (next, error) in [
        (&missing, CheckError::UnknownExpectation(0..57)),
        (&forbid, CheckError::ForbiddenExpectation(0..57)),
        (&enabled, CheckError::DuplicateExpectation(58..115)),
    ] {
        assert_eq!(
            saved.recheck(next, limits),
            Err(ModuleError::Check { module: 7, error })
        );
    }
    let off = Rules::compile(&[RULE], |_, _| Level::Allow).unwrap();
    let zero = Limits { work: 0, findings: 0 };
    assert_eq!(
        saved
            .recheck(&off, zero)
            .unwrap()
            .into_owned()
            .into_iter()
            .collect::<Vec<_>>(),
        [(1, vec![])]
    );
    let skipped = prepare(&off, "mod absent;");
    let empty = skipped.check_linked(2, zero, |_, _| None).unwrap();
    assert_eq!(empty.recheck(&enabled, limits), Err(ModuleError::Unprepared(2)));
    assert_eq!(saved.findings()[&7], []);
}

/// One stored attribute can produce several findings. The first excess follows definition order,
/// even if the final presentation sorts the same findings in the opposite order.
#[test]
fn grouped_matches_keep_the_global_budgets() {
    let old = Rules::compile(&[RULE], |_, level| level).unwrap();
    let file = RuleFile {
        name: "new",
        bytes: b"v1 workspace::z attribute expect => Z.\nv1 workspace::a attribute expect => A.",
    };
    let both = Rules::compile(&[file], |_, level| level).unwrap();
    let input = "#[expect(unused)] fn f() {}";
    let original = prepare(&old, input);
    let linked = original.check_linked(5, Limits::default(), |_, _| None).unwrap();
    let prepared = prepare(&both, input);
    for (limits, error) in [
        (Limits { work: 1, findings: 2 }, CheckError::Work(0..17)),
        (
            Limits { work: 2, findings: 1 },
            CheckError::RuleLimit {
                limit: RuleLimit::Findings,
                rule: "workspace::a",
                origin: Origin::Workspace {
                    file: "new",
                    range: 42..54,
                },
                range: 0..17,
            },
        ),
    ] {
        let failure = Err(ModuleError::Check { module: 5, error });
        assert_eq!(linked.recheck(&both, limits).map(std::borrow::Cow::into_owned), failure);
        assert_eq!(prepared.check(5, limits, |_, _| None), failure);
    }
}
