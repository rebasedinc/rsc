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
