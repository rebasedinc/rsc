//! Macro, method and call patterns of workspace rules through each public entry point.

use rsc_lint::{DefinitionProblem, Finding, Limits, ModuleError, RuleFile, Rules, UNFULFILLED_EXPECTATION};
use rsc_syntax::{Edition, parse};

const RULES: &[u8] = b"v1 workspace::no_dbg macro dbg => Remove the debug macro.
v1 workspace::no_unwrap method unwrap => Handle the error.
v1 workspace::no_exit call process::exit => Return an error from main.
v1 workspace::no_vec call Vec::new => Give the capacity.
";

const SOURCE: &str = r#"use std::process;
fn f(x: Option<u8>) -> u8 {
    dbg!(x);
    let v = std::dbg!(x).unwrap();
    process::exit(1);
    std::process::exit(2);
    exit(3);
    x.unwrap_or(0);
    let _ = Vec::<u8>::new();
    // dbg!(x) and "x.unwrap()" stay silent.
    println!("{}", x.unwrap());
    assert!(vec![Vec::new()].is_empty(), "{:?}", dbg!(x));
    m!(x => x.unwrap());
    v
}
"#;

fn compile(bytes: &[u8]) -> Rules<'_> {
    Rules::compile(&[RuleFile { name: "team", bytes }], |_, level| level).expect("valid syntax rules")
}

fn rows<'a>(findings: &[Finding<'a>], source: &'a str) -> Vec<(&'a str, &'a str)> {
    findings
        .iter()
        .map(|f| (f.rule, source.get(f.range.clone()).unwrap_or_default()))
        .collect()
}

/// A rule matches the written path when it ends with the rule's segments, without generic arguments.
/// The range is the macro path and `!`, the method name or the called path. A macro group that holds one expression,
/// such as the arguments of `println!`, `assert!` and `vec!`, is checked too, also inside another group.
/// A shorter path, another method, a comment, a string and a group that holds no expression stay silent.
/// An edit inside a group gives the findings of a clean check. Before, `println!("{}", x.unwrap())` gave no finding.
#[test]
fn rules_match_macros_methods_and_calls() {
    let rules = compile(RULES);
    let tree = parse(SOURCE.as_bytes(), Edition::E2024);
    let found = rules.check(&tree, Limits::default()).unwrap();
    assert_eq!(
        rows(&found, SOURCE),
        [
            ("workspace::no_dbg", "dbg!"),
            ("workspace::no_dbg", "std::dbg!"),
            ("workspace::no_unwrap", "unwrap"),
            ("workspace::no_exit", "process::exit"),
            ("workspace::no_exit", "std::process::exit"),
            ("workspace::no_vec", "Vec::<u8>::new"),
            ("workspace::no_unwrap", "unwrap"),
            ("workspace::no_vec", "Vec::new"),
            ("workspace::no_dbg", "dbg!"),
        ]
    );
    let edited = SOURCE.replace("println!(\"{}\", x.unwrap())", "println!(\"{}\", x.expect(\"x\"))");
    let next = parse(edited.as_bytes(), Edition::E2024);
    let revised = rules
        .check_file(&tree, Limits::default())
        .and_then(|file| file.update(&next, Limits::default()))
        .unwrap();
    assert_eq!(revised.findings(), rules.check(&next, Limits::default()).unwrap());
    assert_eq!(revised.findings().len(), found.len() - 1);
}

/// A native expectation on a module covers each match inside it. An expectation without a match stays visible.
#[test]
fn an_expectation_covers_a_test_module() {
    let source = "#[cfg_attr(any(), expect(workspace::no_unwrap, reason = \"Tests can unwrap.\"))]\nmod tests {\n    fn t() {\n        Some(1).unwrap();\n    }\n}\n#[cfg_attr(any(), expect(workspace::no_unwrap, reason = \"Nothing here.\"))]\nmod clean {}\n";
    let rules = compile(RULES);
    let found = rules
        .check(&parse(source.as_bytes(), Edition::E2024), Limits::default())
        .unwrap();
    assert_eq!(
        rows(&found, source),
        [(
            UNFULFILLED_EXPECTATION,
            "#[cfg_attr(any(), expect(workspace::no_unwrap, reason = \"Nothing here.\"))]"
        )]
    );
}

/// The reader names the invalid path, the option that only an attribute takes and an unknown input.
#[test]
fn invalid_syntax_rules_name_their_cause() {
    for (line, problem, text) in [
        (
            "v1 workspace::m method a::b => M.",
            DefinitionProblem::Attribute,
            "a::b",
        ),
        (
            "v1 workspace::m call std::1x => M.",
            DefinitionProblem::Attribute,
            "std::1x",
        ),
        (
            "v1 workspace::m macro dbg without(reason) => M.",
            DefinitionProblem::Predicate,
            "without(reason)",
        ),
        ("v1 workspace::m type std => M.", DefinitionProblem::Input, "type"),
    ] {
        let error = Rules::compile(
            &[RuleFile {
                name: "team",
                bytes: line.as_bytes(),
            }],
            |_, level| level,
        )
        .unwrap_err();
        assert_eq!(
            (error.problem, line.get(error.range).unwrap_or_default()),
            (problem, text),
            "{line}"
        );
    }
}

/// An edit reuses equal items and gives the findings of a clean check at their new offsets.
#[test]
fn an_edit_gives_the_clean_findings() {
    let rules = compile(RULES);
    let first = parse(SOURCE.as_bytes(), Edition::E2024);
    let saved = rules.check_file(&first, Limits::default()).unwrap();
    let edited = format!("fn g() {{\n    dbg!(1);\n}}\n{SOURCE}");
    let tree = parse(edited.as_bytes(), Edition::E2024);
    let updated = saved.update(&tree, Limits::default()).unwrap();
    let clean = rules.check(&tree, Limits::default()).unwrap();
    assert_eq!(updated.findings(), clean);
    assert_eq!(
        rows(&clean, &edited)[..2],
        [("workspace::no_dbg", "dbg!"), ("workspace::no_dbg", "dbg!")]
    );
    assert!(updated.work().reused_items > 0);
    // A recheck that adds syntax rules to a checked file gives the clean findings too.
    let attributes = compile(b"v1 workspace::a attribute allow => A.");
    let plain = attributes.check_file(&tree, Limits::default()).unwrap();
    assert_eq!(rules.recheck(&plain, Limits::default()).unwrap().findings(), clean);
}

/// An expectation on `mod tests;` covers the child file. A recheck that keeps or drops syntax rules needs no tree.
/// A module records only the uses of its own syntax rules, so a recheck with a new syntax rule needs a new preparation.
#[test]
fn linked_modules_and_rechecks() {
    let parent_source = "#[cfg_attr(any(), expect(workspace::no_unwrap, reason = \"Tests can unwrap.\"))]\nmod tests;\nfn f() {\n    Some(1).unwrap();\n}\n";
    let child_source = "fn t() {\n    Some(1).unwrap();\n}\n";
    let rules = compile(RULES);
    let (parent_tree, child_tree) = (
        parse(parent_source.as_bytes(), Edition::E2024),
        parse(child_source.as_bytes(), Edition::E2024),
    );
    let parent = rules.prepare_module(&parent_tree, Limits::default().work).unwrap();
    let child = rules.prepare_module(&child_tree, Limits::default().work).unwrap();
    let checked = parent
        .check_linked(0, Limits::default(), |id, _| (id == 0).then_some((1, &child)))
        .unwrap();
    assert_eq!(
        rows(&checked.findings()[&0], parent_source),
        [("workspace::no_unwrap", "unwrap")]
    );
    assert_eq!(rows(&checked.findings()[&1], child_source), []);

    let mut same = RULES.to_vec();
    same.extend_from_slice(b"v1 workspace::a attribute allow => A.\n");
    let other = compile(&same);
    let found = checked.recheck(&other, Limits::default()).unwrap();
    assert_eq!(rows(&found[&0], parent_source), [("workspace::no_unwrap", "unwrap")]);
    assert_eq!(rows(&found[&1], child_source), []);
    let mut wider = RULES.to_vec();
    wider.extend_from_slice(b"v1 workspace::no_some call Some => Name the value.\n");
    let wider = compile(&wider);
    assert_eq!(
        checked.recheck(&wider, Limits::default()).unwrap_err(),
        ModuleError::Unprepared(0)
    );

    let attributes = compile(b"v1 workspace::a attribute allow => A.");
    let plain = attributes.prepare_module(&child_tree, Limits::default().work).unwrap();
    let linked = plain.check_linked(1, Limits::default(), |_, _| None).unwrap();
    assert_eq!(
        linked.recheck(&rules, Limits::default()).unwrap_err(),
        ModuleError::Unprepared(1)
    );
}

/// A path rule matches a written path that the rule's segments end or begin: a leaf of a `use` tree, a type,
/// a callee and a macro path. A group leaf reports its own segments. The import binds `Mutex`, so `Mutex::new` matches.
#[test]
fn path_rules_match_imports_types_and_heads() {
    let rules = compile(
        b"v1 workspace::no_mutex path std::sync::Mutex => Use parking_lot.\nv1 workspace::no_log path log => Use tracing.\n",
    );
    let source = "use std::sync::{Arc, Mutex};\nuse std::sync::Mutex as Lock;\nuse std::{collections::HashMap, sync::{self, mpsc}};\nuse log::info;\nfn f(m: std::sync::Mutex<u8>) {\n    let _ = std::sync::Mutex::new(0);\n    let _ = Mutex::new(0);\n    log::warn!(\"x\");\n    let _: Vec<std::sync::Mutex<u8>> = Vec::new();\n}\n";
    let found = rules
        .check(&parse(source.as_bytes(), Edition::E2024), Limits::default())
        .unwrap();
    assert_eq!(
        rows(&found, source),
        [
            ("workspace::no_mutex", "Mutex"),
            ("workspace::no_mutex", "std::sync::Mutex"),
            ("workspace::no_log", "log::info"),
            ("workspace::no_mutex", "std::sync::Mutex<u8>"),
            ("workspace::no_mutex", "std::sync::Mutex::new"),
            ("workspace::no_mutex", "Mutex::new"),
            ("workspace::no_log", "log::warn"),
            ("workspace::no_mutex", "std::sync::Mutex<u8>"),
        ]
    );
}

/// A call, a macro and a path follow the `use` items of their module, also through a rename, `self` in a group and
/// `use super::*`. A module without the import keeps the written path. Before, `exit(1)` gave no finding.
#[test]
fn rules_follow_the_imports_of_their_module() {
    let rules = compile(
        b"v1 workspace::no_exit call std::process::exit => E.\nv1 workspace::no_info macro log::info => I.\nv1 workspace::no_mutex path std::sync::Mutex => M.\n",
    );
    let source = "use std::process::{self, exit};\nuse std::process::exit as quit;\nuse log::info;\nuse std::sync::Mutex;\nfn f() {\n    exit(1);\n    process::exit(2);\n    quit(3);\n    info!(\"x\");\n    let _ = Mutex::new(0);\n}\nmod plain {\n    fn g() {\n        exit(4);\n    }\n}\nmod tests {\n    use super::*;\n    fn t() {\n        exit(5);\n    }\n}\n";
    let found = rules
        .check(&parse(source.as_bytes(), Edition::E2024), Limits::default())
        .unwrap();
    assert_eq!(
        rows(&found, source),
        [
            ("workspace::no_mutex", "std::sync::Mutex"),
            ("workspace::no_exit", "exit"),
            ("workspace::no_exit", "process::exit"),
            ("workspace::no_exit", "quit"),
            ("workspace::no_info", "info!"),
            ("workspace::no_mutex", "Mutex::new"),
            ("workspace::no_exit", "exit"),
        ]
    );
}

/// An unchanged item can depend on a `use` outside it. A changed import gives the clean findings.
/// An edit that keeps the imports still reuses equal items.
#[test]
fn an_import_edit_gives_the_clean_findings() {
    let rules = compile(b"v1 workspace::no_exit call std::process::exit => E.\n");
    let before = parse(b"use std::process::exit;\nfn f() {\n    exit(1);\n}\n", Edition::E2024);
    let saved = rules.check_file(&before, Limits::default()).unwrap();
    assert_eq!(saved.findings().len(), 1);
    for (source, reused) in [
        (&b"use other::exit;\nfn f() {\n    exit(1);\n}\n"[..], false),
        (b"use std::process::exit;\nfn g() {}\nfn f() {\n    exit(1);\n}\n", true),
    ] {
        let tree = parse(source, Edition::E2024);
        let updated = saved.update(&tree, Limits::default()).unwrap();
        assert_eq!(updated.findings(), rules.check(&tree, Limits::default()).unwrap());
        assert_eq!(updated.work().reused_items > 0, reused);
    }
}
