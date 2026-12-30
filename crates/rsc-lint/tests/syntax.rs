//! Macro, method and call patterns of workspace rules through each public entry point.

use rsc_lint::{
    DefinitionProblem, Finding, Level, Limits, ModuleError, RuleFile, Rules, UNFULFILLED_EXPECTATION, Work,
};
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

/// Changing severity rescanned every imported call. Replay must still reject a forbidden expectation.
/// Replacing the selected path under the same rule name must discard the earlier matches.
#[test]
fn a_level_change_reuses_calls() {
    let tree = parse(
        br#"use std::process::exit;
        #[cfg_attr(any(), expect(workspace::stop, reason = "Test."))]
        fn hidden() { exit(1); }
        fn run() { exit(2); }"#,
        Edition::E2024,
    );
    let select = |level| {
        Rules::compile(
            &[RuleFile {
                name: "project",
                bytes: b"v1 workspace::stop call std::process::exit => Stop.",
            }],
            |name, original| if name == "workspace::stop" { level } else { original },
        )
        .unwrap()
    };
    let limits = Limits::default();
    let warn = select(Level::Warn);
    let saved = warn.check_file(&tree, limits).unwrap();
    let deny = select(Level::Deny);
    let updated = deny.recheck(&saved, limits).unwrap();
    assert_eq!(updated.findings(), deny.check(&tree, limits).unwrap());
    assert_eq!(updated.work(), Work::default());
    assert_eq!(updated.findings()[0].level, Level::Deny);
    let forbid = select(Level::Forbid);
    assert_eq!(
        forbid.recheck(&updated, limits).unwrap_err(),
        forbid.check(&tree, limits).unwrap_err()
    );
    let changed = compile(b"v1 workspace::stop call std::process::abort => Stop.");
    let fresh = changed.recheck(&updated, limits).unwrap();
    assert_eq!(fresh.findings(), changed.check(&tree, limits).unwrap());
    assert_eq!(fresh.findings()[0].rule, UNFULFILLED_EXPECTATION);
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

/// A path rule follows a type in its own module. The impl used to escape the rule after an import changed.
/// Renaming the outer module must invalidate the path even when the inner module has the same bytes.
#[test]
fn local_type_paths() {
    let rules = compile(b"v1 workspace::bag path outer::left::Bag => Use another bag.\n");
    let source = "mod outer { mod left { struct Bag; impl Bag {} fn f<Bag>(_: Bag) {} fn g(_: Bag) {} } }";
    let renamed = source.replace("outer", "other");
    let before = parse(source.as_bytes(), Edition::E2024);
    let after = parse(renamed.as_bytes(), Edition::E2024);
    let limits = Limits::default();
    let saved = rules.check_file(&before, limits).unwrap();
    let start = source.find("Bag {}").unwrap();
    let last = source.rfind("Bag").unwrap();
    saved
        .verify_example("workspace::bag", &[start..start + 3, last..last + 3])
        .unwrap();
    let updated = saved.update(&after, limits).unwrap();
    assert!(updated.findings().is_empty());
    assert_eq!(updated.findings(), rules.check(&after, limits).unwrap());
    assert_eq!(updated.update(&before, limits).unwrap().findings(), saved.findings());
}

/// An unchanged item can depend on a `use` outside it. A changed import gives the clean findings.
/// An edit that keeps the imports still reuses equal items.
#[test]
fn an_import_edit_gives_the_clean_findings() {
    let rules = compile(b"v1 workspace::no_exit call std::process::exit => E.\n");
    let before = parse(b"use std::process::exit;\nfn f() {\n    exit(1);\n}\n", Edition::E2024);
    let limits = Limits::default();
    let saved = rules.check_file(&before, limits).unwrap();
    let module = rules.module_revision(&before, limits.work).unwrap();
    assert_eq!(saved.findings().len(), 1);
    for (source, reused) in [
        (&b"use other::exit;\nfn f() {\n    exit(1);\n}\n"[..], false),
        (b"use std::process::exit;\nfn g() {}\nfn f() {\n    exit(1);\n}\n", true),
    ] {
        let tree = parse(source, Edition::E2024);
        let updated = saved.update(&tree, limits).unwrap();
        let prepared = module.update(&tree, limits.work).unwrap().into_prepared();
        let linked = prepared.check(0, limits, |_, _| None).unwrap();
        assert_eq!(updated.findings(), rules.check(&tree, limits).unwrap());
        assert_eq!(updated.findings(), linked[&0]);
        assert_eq!(updated.work().reused_items > 0, reused);
    }
}

/// Moving a sibling aligned identical calls in different modules. One call lost its warning on edit.
/// A parent import affects a child with `use super::*`. A child with its own import can keep its findings.
#[test]
fn moved_modules_use_their_own_imports() {
    let rules = compile(b"v1 workspace::no_exit call std::process::exit => E.\n");
    let limits = Limits::default();
    let own = "mod own { use std::process::exit; fn f() { exit(1); } }";
    let other = "mod other { use std::hint::black_box as exit; fn f() { exit(1); } }";
    let child = "mod child { use super::*; fn f() { exit(2); } }";
    let check = |left: &str, right: &str, expected| {
        let [before, after] = [left, right].map(|source| parse(source.as_bytes(), Edition::E2024));
        let saved = rules.check_file(&before, limits).unwrap();
        let module = rules.module_revision(&before, limits.work).unwrap();
        let updated = saved.update(&after, limits).unwrap();
        let prepared = module.update(&after, limits.work).unwrap().into_prepared();
        let clean = rules.check(&after, limits).unwrap();
        assert_eq!(clean.len(), expected);
        assert_eq!(updated.findings(), clean);
        assert_eq!(prepared.check(0, limits, |_, _| None).unwrap()[&0], clean);
        assert_eq!(updated.work().reused_items, prepared.work().reused_items);
        updated.work().reused_items
    };
    let a = format!("{own}{other}fn g() {{}}");
    let b = format!("fn g() {{}}{own}{other}");
    check(&a, &b, 1);
    check(&b, &a, 1);
    let a = format!("use std::process::exit;{own}{child}");
    let b = format!("use std::hint::black_box as exit;{own}{child}");
    assert_eq!(check(&a, &b, 1), 1);
    assert_eq!(check(&b, &a, 2), 1);
}

/// An item hides a value import throughout its block. A new alias changed an unchanged nested call.
/// Reusing that function kept the old warning. The next function must still use the module import.
#[test]
fn block_items_hide_imports() {
    let rules = compile(b"v1 workspace::no_exit call std::process::exit => Return an error.\n");
    let source = "use std::process::exit;
        mod m { use super::*; fn exit(_: i32) {} fn call() { exit(1); } }
        mod t { use super::*; struct exit(i32); fn call() { exit(6); } }
        fn run() {
            { exit(2); fn exit(_: i32) {} }
            { const exit: fn(i32) -> i32 = std::hint::black_box; exit(3); }
            { struct exit(i32); exit(7); }
            mod inner { fn exit(_: i32) {} fn call() { exit(8); } }
            mod own { use std::process::exit; fn call() { exit(9); } }
            fn nested() { exit(4); }
            use std::hint::{black_box as quit};
        }
        fn outside() { exit(5); }";
    let changed = source.replace("as quit", "as exit");
    let before = parse(source.as_bytes(), Edition::E2024);
    let after = parse(changed.as_bytes(), Edition::E2024);
    let limits = Limits::default();
    let saved = rules.check_file(&before, limits).unwrap();
    let at = |call: &str| {
        let start = source.find(call).unwrap();
        start..start + 4
    };
    let name = "workspace::no_exit";
    saved
        .verify_example(name, &[at("exit(9)"), at("exit(4)"), at("exit(5)")])
        .unwrap();
    let updated = saved.update(&after, limits).unwrap();
    updated.verify_example(name, &[at("exit(9)"), at("exit(5)")]).unwrap();
    assert_eq!(updated.findings(), rules.check(&after, limits).unwrap());
    assert_eq!(updated.update(&before, limits).unwrap().findings(), saved.findings());
}

/// A local module changes the target of an unchanged call. A value with the same name leaves it alone.
/// Unit constructors, record literals and types used to match a hidden import.
#[test]
fn qualified_imports() {
    let rules = compile(
        b"v1 workspace::bag path left::Bag => Use another bag.\nv1 workspace::exit call std::process::exit => Return an error.\n",
    );
    let source = "mod left { pub struct Bag; } use left::Bag; use std::process;
        fn host() {
            mod another { pub fn exit(_: i32) {} }
            fn child() { process::exit(1); }
            { struct Bag; let _: Bag = Bag; }
            { struct Bag { n: i32 } let _: Bag = Bag { n: 1 }; }
        }
        fn real() { fn Bag() {} let _: Option<Bag> = None; fn process() {} process::exit(2); }";
    let changed = source.replace("mod another", "mod process");
    let before = parse(source.as_bytes(), Edition::E2024);
    let after = parse(changed.as_bytes(), Edition::E2024);
    let limits = Limits::default();
    let saved = rules.check_file(&before, limits).unwrap();
    let updated = saved.update(&after, limits).unwrap();
    let calls: Vec<_> = source
        .match_indices("process::exit")
        .map(|(i, s)| i..i + s.len())
        .collect();
    saved.verify_example("workspace::exit", &calls).unwrap();
    updated.verify_example("workspace::exit", &calls[1..]).unwrap();
    assert_eq!(
        rows(updated.findings(), &changed),
        [
            ("workspace::bag", "left::Bag"),
            ("workspace::bag", "Bag"),
            ("workspace::exit", "process::exit")
        ]
    );
    assert_eq!(updated.findings(), rules.check(&after, limits).unwrap());
}

/// A renamed parameter hides a module even inside an unchanged method.
/// Expanding the hidden import gave a false warning on both fresh and reused methods.
#[test]
fn generic_parameters_hide_imports() {
    let rules = compile(b"v1 workspace::exit call std::process::exit => Return an error.\n");
    let source = "use std::process;
trait Exit { fn exit(_: i32); }
trait Run<another: Exit> { fn quit() { process::exit(1); } }
fn real() { process::exit(2); }
";
    let changed = source.replace("another", "process");
    let [before, after] = [source, &changed].map(|s| parse(s.as_bytes(), Edition::E2024));
    let limits = Limits::default();
    let saved = rules.check_file(&before, limits).unwrap();
    let updated = saved.update(&after, limits).unwrap();
    let calls = [89..102, 123..136];
    saved.verify_example("workspace::exit", &calls).unwrap();
    updated.verify_example("workspace::exit", &calls[1..]).unwrap();
    assert_eq!(updated.findings(), rules.check(&after, limits).unwrap());
    assert_eq!(updated.update(&before, limits).unwrap().findings(), saved.findings());
}

/// A const parameter hides an imported value inside a method. It leaves an imported module visible.
#[test]
fn const_parameters_hide_only_values() {
    let rules = compile(
        b"v1 workspace::size path limits::N => Select a size.\nv1 workspace::exit call std::process::exit => Return an error.\n",
    );
    let source = "mod limits { pub const N: usize = 1; }
        use limits::N;
        use std::process;
        trait Count<const N: usize, const process: usize> {
            fn size() -> usize { N }
            fn stop() { process::exit(1); }
        }
        fn outside() -> usize { N }";
    let tree = parse(source.as_bytes(), Edition::E2024);
    let found = rules.check(&tree, Limits::default()).unwrap();
    assert_eq!(
        rows(&found, source),
        [
            ("workspace::size", "limits::N"),
            ("workspace::exit", "process::exit"),
            ("workspace::size", "N")
        ]
    );
}

/// A local hides a value import in its scope. Expanding the local as the import gave a false project warning.
/// A function before the local can call the import. After the local, the same call gives E0434.
#[test]
fn locals_hide_imports_in_their_own_scope() {
    let rules = compile(b"v1 workspace::no_exit call std::process::exit => Return an error.\n");
    let source = "use std::process::exit;
fn run(exit: fn(i32)) { exit(1); }
fn test() {
    {
        fn earlier() { exit(0); }
        let exit = |_: i32| {};
        fn inner() { exit(2); }
        exit(3);
        dbg!(exit(4));
    }
    exit(5);
}";
    let tree = parse(source.as_bytes(), Edition::E2024);
    let saved = rules.check_file(&tree, Limits::default()).unwrap();
    let at = |call: &str| {
        let start = source.find(call).unwrap();
        start..start + 4
    };
    saved
        .verify_example("workspace::no_exit", &[at("exit(0)"), at("exit(5)")])
        .unwrap();
    let edited = source.replace("let exit", "let quit");
    let next = parse(edited.as_bytes(), Edition::E2024);
    let updated = saved.update(&next, Limits::default()).unwrap();
    updated
        .verify_example(
            "workspace::no_exit",
            &[
                at("exit(0)"),
                at("exit(2)"),
                at("exit(3)"),
                at("exit(4)"),
                at("exit(5)"),
            ],
        )
        .unwrap();
    assert_eq!(updated.findings(), rules.check(&next, Limits::default()).unwrap());
}
