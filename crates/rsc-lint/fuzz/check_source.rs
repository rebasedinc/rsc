//! Check selected rules and original ranges. Compare edits, policy changes, and undo with clean checks.

use rsc_lint::{
    CheckError, CheckedFile, Finding, Level, Limits, LinkProblem, ModuleError, ModuleFindings, Origin, PreparedModule,
    RuleFile, Rules, UNFULFILLED_EXPECTATION,
    analysis::{Source, outline, store::Store},
    clippy::verified::{Package, check_crate},
    resolve::expand::{Expanded, Traced},
};
use rsc_syntax::{Edition, SyntaxTree, parse};

const POLICY: RuleFile<'static> = RuleFile {
    name: "policy",
    bytes: include_bytes!("../tests/fixtures/repository.rules"),
};

// Syntax rules take the edit, undo, policy and module comparisons too.
const SYNTAX: RuleFile<'static> = RuleFile {
    name: "syntax",
    bytes:
        b"v1 workspace::no_dbg macro dbg => D.\nv1 workspace::no_unwrap method unwrap => U.\nv1 workspace::no_new call Vec::new => N.\nv1 workspace::no_mutex path std::sync::Mutex => P.\n",
};

pub(super) fn input(bytes: &[u8]) {
    let rules = Rules::compile(&[POLICY, SYNTAX], |_, level| level).expect("committed rule definitions");
    if let Some(split) = bytes.iter().position(|&b| b == 0) {
        let before = parse(&bytes[..split], Edition::E2024);
        let after = parse(&bytes[split + 1..], Edition::E2024);
        // The target caps source size. Compare complete answers without an artificial work or output cutoff.
        let limits = Limits {
            work: usize::MAX,
            findings: bytes.len(),
        };
        check_module_edit(&rules, &before, &after, limits);
        if let Ok(previous) = rules.check_file(&before, limits) {
            let revised = previous.update(&after, limits);
            let clean = rules.check(&after, limits);
            assert_eq!(revised.as_ref().map(|next| next.findings()), clean.as_deref());
            // A moved match can acquire a new enclosing expectation. Undo must restore its original scope.
            if let Ok(next) = revised {
                let restored = next.update(&before, limits).expect("previously checked source");
                assert_eq!(restored.findings(), previous.findings());

                change_policy(&next, &before, &after, limits);
                check_child(&rules, &after, next.findings());
            }
        }
    }
    if let Some((first, second)) = bytes
        .iter()
        .position(|&b| b == 0)
        .map(|at| (&bytes[..at], &bytes[at + 1..]))
    {
        check_outlines([first, second]);
    }
    crate_check(bytes);
    let tree = parse(bytes, Edition::E2024);
    match rules.check(&tree, Limits::default()) {
        Ok(findings) => {
            assert!(findings.is_sorted_by_key(|f| (f.range.start, f.range.end, f.rule)));
            for finding in findings {
                assert!(finding.range.start < finding.range.end && finding.range.end <= bytes.len());
                assert!(rules.iter().any(|r| r.name == finding.rule && r.level != Level::Allow));
            }
        }
        Err(error) => {
            let range = match error {
                CheckError::Syntax(error) => error.range,
                CheckError::Work(range)
                | CheckError::InvalidExpectation(range)
                | CheckError::DuplicateExpectation(range)
                | CheckError::ExternalModule(range)
                | CheckError::ForbiddenExpectation(range)
                | CheckError::UnknownExpectation(range)
                | CheckError::ExpectationScope(range) => range,
                CheckError::RuleLimit {
                    rule, origin, range, ..
                } => {
                    if let Origin::Workspace { file, range } = origin {
                        let definitions = if file == SYNTAX.name { SYNTAX } else { POLICY };
                        assert_eq!(definitions.bytes.get(range), Some(rule.as_bytes()));
                    }
                    range
                }
            };
            assert!(range.start <= range.end && range.end <= bytes.len());
        }
    }
}

// A directive may cross a module boundary even when the single-file check cannot complete.
// Give each declaration its own instance of the same child. Compare full results, errors and undo.
fn check_module_edit(rules: &Rules<'static>, before: &SyntaxTree<'_>, after: &SyntaxTree<'_>, limits: Limits) {
    let Ok(previous) = rules.module_revision(before, limits.work) else {
        return;
    };
    let child = rules
        .prepare_module(&parse(b"#[allow(unused)] fn f() {}", before.edition()), limits.work)
        .expect("fixed child");
    let check = |root: &PreparedModule<'_, 'static>| root.check(0, limits, |_, range| Some((range.start + 1, &child)));
    let updated = previous.update(after, limits.work);
    let clean = rules.prepare_module(after, limits.work);
    assert_eq!(updated.as_ref().map(|r| check(r.prepared())), clean.as_ref().map(check));
    if let Ok(next) = updated {
        let restored = next.update(before, limits.work).expect("previously prepared module");
        assert_eq!(check(restored.prepared()), check(previous.prepared()));
    }
}

// Switch to direct attributes, remove the reason predicate, then disable that rule and undo the edit.
fn change_policy(next: &CheckedFile<'_, '_, '_>, before: &SyntaxTree<'_>, after: &SyntaxTree<'_>, limits: Limits) {
    let file = RuleFile {
        name: "edited",
        bytes:
            b"v1 workspace::expect_reason attribute expect => Review.\nv1 workspace::handwritten_allow attribute allow => Explain.",
    };
    let changed = Rules::compile(&[file, SYNTAX], |_, _| Level::Deny).expect("edited policy");
    let revised = changed.recheck(next, limits).expect("same identities and legal scopes");
    assert_eq!(
        revised.findings(),
        changed.check(after, limits).expect("clean edited policy")
    );

    let off = Rules::compile(&[POLICY, SYNTAX], |name, level| match name {
        "workspace::expect_reason" => Level::Allow,
        _ => level,
    })
    .expect("reduced policy");
    let reduced = off.recheck(&revised, limits).expect("disabling one predicate");
    assert_eq!(reduced.findings(), off.check(after, limits).expect("reduced check"));
    let undo = reduced
        .update(before, limits)
        .expect("original source under reduced policy");
    assert_eq!(
        undo.findings(),
        off.check(before, limits).expect("reduced original check")
    );
}

// A parent can consume only visible matches of its own rule. Nested directives keep their matches.
fn check_child(rules: &Rules<'_>, tree: &SyntaxTree<'_>, clean: &[Finding<'_>]) {
    let marker = br#"#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = "case"))] mod child;"#;
    let root = parse(marker, tree.edition());
    let parent = rules.prepare_module(&root, 256).expect("fixed parent");
    let child = rules
        .prepare_module(tree, usize::MAX)
        .expect("previously checked input");
    let limits = Limits {
        work: usize::MAX,
        findings: clean.len() + 1,
    };
    let result = parent.check_linked(0, limits, |id, _| (id == 0).then_some((1, &child)));
    if let Err(ModuleError::Link {
        parent: 1,
        problem: LinkProblem::Missing,
        range,
    }) = &result
    {
        // The input itself declares another file. The pair supplies no bytes for it.
        assert!(range.start < range.end && range.end <= tree.source().len());
        return;
    }
    let linked = result.expect("complete parent and child");
    check_scope(linked.findings(), clean);

    // Dropping conditional coverage can leave the parent marker unfulfilled.
    // The file check supplies the visible matches under the new selection.
    let file = RuleFile {
        name: "temporary",
        bytes:
            b"v1 workspace::extra attribute derive => Review.\nv1 workspace::expect_reason attribute expect => Review.\nv1 workspace::handwritten_allow attribute allow => Explain.",
    };
    let next = Rules::compile(&[file, SYNTAX], |_, level| level).expect("temporary definitions");
    let more = Limits {
        work: usize::MAX,
        findings: tree.source().len() + 1,
    };
    let clean = next.check(tree, more).expect("same legal directives");
    let current = linked.recheck(&next, more).expect("complete linked result");
    check_scope(&current, &clean);
}

fn check_scope(rows: &ModuleFindings<'_>, clean: &[Finding<'_>]) {
    const RULE: &str = "workspace::handwritten_allow";
    assert!(rows[&1].iter().eq(clean.iter().filter(|f| f.rule != RULE)));
    if clean.iter().any(|f| f.rule == RULE) {
        assert_eq!(rows[&0], []);
    } else {
        let stale = &rows[&0];
        assert_eq!(stale.len(), 1);
        assert_eq!(
            (stale[0].rule, stale[0].expected_rule, stale[0].range.clone()),
            (UNFULFILLED_EXPECTATION, Some(RULE), 0..73)
        );
    }
}

// The input gives two files of one library. The findings of each one and the record stay the same when the other file is
// its outline.
fn check_outlines(files: [&[u8]; 2]) {
    let check = |files: [&[u8]; 2], asked: &str| {
        let input = rsc_lint::resolve::Input {
            edition: Edition::E2024,
            crates: &[],
            cfg: &|name: &str, _: Option<&str>| (name != "open").then_some(false),
        };
        let load = |path: &str| match path {
            "lib.rs" => Some(&b"pub mod a; pub mod b;"[..]),
            "a.rs" => Some(files[0]),
            "b.rs" => Some(files[1]),
            _ => None,
        };
        let view = Expanded::read("fuzz", "lib.rs", input, &(), load, || false).ok()?;
        let expanded = view.facts();
        let facts = view.written(&expanded);
        let config = rsc_lint::clippy::config::ClippyConfig::default();
        let package = Package {
            minor: u32::MAX,
            patch: 0,
            config: &config,
            crates: &[],
            macros: &[],
            library: Some("fuzz"),
            harness: false,
        };
        let code = Source::new(&expanded);
        let asked = |path: &str| path == asked;
        let found = check_crate(&facts, &code, Store::standard(), &package, asked, |_| Level::Warn);
        let outlines = files.iter().zip(["a.rs", "b.rs"]);
        let outlines: Vec<_> = outlines
            .map(|(file, path)| outline(file, &code.bodies(&facts).remove(path).unwrap_or_default()))
            .collect();
        Some((format!("{found:?}"), outlines))
    };
    for (at, path) in ["a.rs", "b.rs"].into_iter().enumerate() {
        let Some((clean, outlines)) = check(files, path) else {
            return;
        };
        let mut shown = files;
        shown[1 - at] = &outlines[1 - at];
        assert_eq!(check(shown, path), Some((clean, outlines)), "{path}");
    }
}

// The crate check reads the input as a crate root with each rule on. Each finding names a pinned rule, keeps an
// effective level and lies in the file. A proved edit adds no syntax error to a file without one.
fn crate_check(bytes: &[u8]) {
    let input = rsc_lint::resolve::Input {
        edition: Edition::E2024,
        crates: &[],
        cfg: &|_: &str, _: Option<&str>| Some(false),
    };
    let load = |p: &str| (p == "lib.rs").then_some(bytes);
    let Ok(view) = Traced::read("fuzz", "lib.rs", input, load, || false) else {
        return;
    };
    let expanded = view.facts();
    let facts = view.written(&expanded);
    let (_, tree) = expanded.files().next().expect("root");
    let valid = parse(bytes, Edition::E2024).diagnostics().is_empty();
    for token in view.occurrences("lib.rs") {
        assert!(tree.source().get(token.range.clone()).is_some());
        assert!(bytes.get(token.span.range.clone()).is_some());
        assert_eq!(view.origin("lib.rs", token.range.start), Some(token));
    }
    let config = rsc_lint::clippy::config::ClippyConfig::default();
    let package = Package {
        minor: u32::MAX,
        patch: 0,
        config: &config,
        crates: &[],
        macros: &[],
        library: None,
        harness: false,
    };
    let code = Source::new(&expanded);
    let (hits, _) = check_crate(&facts, &code, Store::standard(), &package, |_| true, |_| Level::Warn);
    for (file, found) in hits {
        assert_eq!(file, 0);
        let Ok((level, hit)) = found else { continue };
        assert_ne!(level, Level::Allow);
        assert!(rsc_lint::catalog::clippy(hit.rule).is_some());
        assert!(bytes.get(hit.range.clone()).is_some());
        assert!(!hit.proved || hit.edits.len() == 1);
        for (edit, _, text) in hit.edits {
            assert!(bytes.get(edit.clone()).is_some());
            if hit.proved && valid {
                let mut next = bytes.to_vec();
                next.splice(edit, hit.correction.as_ref().unwrap_or(&text).bytes());
                assert_eq!(parse(&next, Edition::E2024).diagnostics(), [], "{}", hit.rule);
            }
        }
    }
}
