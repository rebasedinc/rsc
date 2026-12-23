//! Check selected rules and original ranges. Compare edits, policy changes, and undo with clean checks.

use rsc_lint::{
    CheckError, CheckedFile, Finding, Level, Limits, LinkProblem, ModuleError, ModuleFindings, Origin, PreparedModule,
    RuleFile, Rules, UNFULFILLED_EXPECTATION,
    analysis::{Analysis, Base, Deref, Input, Owner},
    clippy::{
        AttributeChecks, GET_FIRST, SourceChecks, element_access, iterator_call, method_edit,
        verified::{Package, check_crate},
    },
};
use rsc_syntax::{Edition, Kind, NodeKind, SyntaxTree, lex, parse};

const POLICY: RuleFile<'static> = RuleFile {
    name: "policy",
    bytes: include_bytes!("../tests/fixtures/repository.rules"),
};

// Syntax rules take the edit, undo, policy and module comparisons too.
const SYNTAX: RuleFile<'static> = RuleFile {
    name: "syntax",
    bytes: b"v1 workspace::no_dbg macro dbg => D.\nv1 workspace::no_unwrap method unwrap => U.\nv1 workspace::no_new call Vec::new => N.\nv1 workspace::no_mutex path std::sync::Mutex => P.\n",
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
    crate_check(bytes);
    let tree = parse(bytes, Edition::E2024);
    if tree.diagnostics().is_empty() {
        if let Ok((_, hits)) = AttributeChecks::new(|_| true).check(&tree, usize::MAX, (1, 102), |_| true) {
            for hit in hits {
                assert!(rsc_lint::catalog::clippy(hit.rule).is_some());
                assert!(hit.site < bytes.len());
                let range = hit.range.clone();
                let original = &bytes[range.clone()];
                assert!(!original.is_empty());
                if let Some((related, _)) = &hit.related {
                    assert!(!bytes[related.clone()].is_empty());
                }
                for (edit, mode, replacement) in hit.edits() {
                    assert_eq!(edit, range);
                    if mode == "MachineApplicable" {
                        for token in lex(original, Edition::E2024) {
                            if matches!(token.kind, Kind::LineComment(_) | Kind::BlockComment(_)) {
                                let comment = &original[token.range];
                                assert!(
                                    replacement
                                        .as_bytes()
                                        .windows(comment.len())
                                        .any(|part| part == comment)
                                );
                            }
                        }
                    }
                }
            }
        }
        let input = Input {
            unit: b"root",
            context: b"replay",
            tree: &tree,
        };
        let analysis = Analysis::new(input);
        let selected = analysis
            .as_ref()
            .map(|facts| facts.methods(input).expect("same revision"));
        let mut patterns = rsc_lint::clippy::PatternChecks::default();
        let mut source = SourceChecks::default();
        for node in tree.root().descendants() {
            source.visit(
                node,
                |_, _| true,
                |hit| {
                    assert!(rsc_lint::catalog::clippy(hit.rule).is_some());
                    // The function around a `let` sets the level for the names that the `let` declares.
                    let local = node.kind() == NodeKind::Statement && hit.site < node.range().start;
                    assert!(local || node.range().contains(&hit.site));
                    let range = hit.range.clone();
                    assert!(
                        node.range().start <= range.start && range.start <= range.end && range.end <= node.range().end
                    );
                    let rule = hit.rule;
                    if rule == "clippy::multiple_bound_locations" {
                        let (other, label) = hit.related.as_ref().expect("second primary range");
                        assert!(label.is_empty() && range.end <= other.start && other.end <= node.range().end);
                    }
                    for (edit, _, replacement) in hit.edits() {
                        if rule == "clippy::single_component_path_imports" {
                            assert!(replacement.is_empty());
                            assert_eq!(edit.start, range.start);
                            assert!(range.end <= edit.end);
                            if edit.end > range.end {
                                assert!(edit.start == 0 || bytes[edit.start - 1] == b'\n');
                                assert!(matches!(&bytes[range.end..edit.end], b"\n" | b"\r\n"));
                            }
                        } else if rule == "clippy::inline_trait_bounds" && !replacement.is_empty() {
                            assert!(edit.is_empty() && range.end < edit.start && edit.start <= node.range().end);
                        } else {
                            assert!(range.start <= edit.start && edit.end <= range.end);
                        }
                        let original = &bytes[edit];
                        match rule {
                            "clippy::let_with_type_underscore" | "clippy::needless_else" => {
                                assert!(replacement.is_empty() && !original.contains(&b'/'));
                            }
                            "clippy::double_parens" => {
                                let inner = original.strip_prefix(b"(").and_then(|s| s.strip_suffix(b")"));
                                assert_eq!(inner.map(<[u8]>::trim_ascii), Some(replacement.as_bytes()));
                            }
                            _ => {}
                        }
                    }
                },
            );
            patterns.visit(
                node,
                |_| true,
                |hit| {
                    assert!(node.range().start <= hit.range.start && hit.range.end <= node.range().end);
                    let original = &bytes[hit.range];
                    assert!(!original.is_empty());
                    if let Some(edit) = hit.replacement {
                        assert!(!original.contains(&b'/'));
                        if edit.is_empty() {
                            assert!(original.contains(&b'_') && original.contains(&b','));
                        } else {
                            assert!(original.starts_with(edit.as_bytes()) && original.ends_with(b"_"));
                        }
                    }
                },
            );
            if let Ok(methods) = selected {
                if let Ok(Some(edit)) = method_edit(node, methods) {
                    let primary = edit.primary;
                    assert!(node.range().start <= primary.start && primary.end <= node.range().end);
                    assert!(primary.start <= edit.range.start && edit.range.end <= primary.end);
                    assert!(!edit.range.is_empty() && !edit.replacement.is_empty());
                }
                match iterator_call(node, methods) {
                    Ok(Some(hit)) => {
                        assert!(node.range().start <= hit.range.start && hit.range.end <= node.range().end);
                        assert!(rsc_lint::catalog::clippy(hit.rule).is_some());
                        if let Some((range, _, _)) = hit.suggestion {
                            assert!(hit.range.start <= range.start && range.end <= hit.range.end);
                            assert!(!range.is_empty());
                            assert!(!node.tokens().any(|(kind, r)| {
                                matches!(
                                    kind,
                                    rsc_syntax::Kind::LineComment(_) | rsc_syntax::Kind::BlockComment(_)
                                ) && range.contains(&r.start)
                            }));
                        }
                    }
                    Ok(None) => {}
                    Err(range) => assert!(node.range().start <= range.start && range.end <= node.range().end),
                }
                match element_access(node, methods) {
                    Err(range) => assert_eq!(range, node.range()),
                    Ok(None) => {}
                    Ok(Some(hit)) if hit.rule != GET_FIRST => {
                        if let Some(edit) = hit.suggestion() {
                            assert!(!node.text().contains(&b'/'));
                            assert!(edit.ends_with(')'));
                        }
                    }
                    Ok(Some(hit)) => {
                        let selected = methods.resolve(node).expect("known method");
                        assert!(matches!(selected.owner, Owner::Slice | Owner::VecDeque));
                        if let Some(edit) = hit.suggestion() {
                            let (receiver, name) = edit.rsplit_once('.').expect("method call");
                            let name = name.strip_suffix("()").expect("no arguments");
                            assert_eq!(methods.replacement(node, name), Ok(selected));
                            match selected.receiver.base {
                                Base::Vec(_) => assert_eq!(selected.adjustments.overloaded, Some(Deref::Vec)),
                                _ => assert_eq!(selected.adjustments.overloaded, None),
                            }
                            let suffix = node
                                .text()
                                .strip_prefix(receiver.as_bytes())
                                .expect("unchanged receiver");
                            assert!(!suffix.contains(&b'/'));
                        }
                    }
                }
            }
            if let Some(hit) = rsc_lint::clippy::precedence(node) {
                let mut end = node.range().start;
                for (range, edit) in hit.edits() {
                    assert!(end <= range.start && range.end <= node.range().end);
                    end = range.end;
                    // Adding parentheses must retain every comment and operand.
                    let keep = |b: &u8| !b.is_ascii_whitespace() && !matches!(b, b'(' | b')');
                    assert!(bytes[range].iter().copied().filter(keep).eq(edit.bytes().filter(keep)));
                }
            }
            rsc_lint::clippy::formatting(node, |hit| {
                let gap = &bytes[hit.range.clone()];
                assert!(node.range().start <= hit.range.start && hit.range.end <= node.range().end);
                if hit.rule == "clippy::possible_missing_comma" {
                    assert!(gap.is_empty());
                }
            });
            if node.kind() == rsc_syntax::NodeKind::Item {
                rsc_lint::clippy::item_visibility(node, |hit| {
                    let source = &bytes[hit.range];
                    assert!(source.starts_with(b"pub") && source.ends_with(b")"));
                    // Only a comment can put a slash in a validated restricted visibility.
                    assert_eq!(hit.suggestion.is_none(), source.contains(&b'/'));
                });
            }
            let Some(literal) = rsc_syntax::LiteralExpr::cast(node) else {
                continue;
            };
            if let Some(hit) = rsc_lint::clippy::raw_string(literal, true, false) {
                let mut edited = Vec::new();
                let mut start = literal.range().start;
                for span in hit.removals() {
                    assert!(start <= span.start && span.start < span.end && span.end <= literal.range().end);
                    edited.extend_from_slice(&bytes[start..span.start]);
                    start = span.end;
                }
                edited.extend_from_slice(&bytes[start..literal.range().end]);
                let mut tokens = rsc_syntax::lex(&edited, Edition::E2024);
                let token = tokens.next().expect("edited literal");
                assert_eq!(token.error, None);
                assert_eq!(token.range, 0..edited.len());
                assert_eq!(quoted_body(literal.text()), quoted_body(&edited));
            }
            rsc_lint::clippy::numeric_literal(literal, rsc_lint::clippy::NumericOptions::default(), |hit| {
                assert!(rsc_lint::catalog::clippy(hit.rule).is_some());
                for (mode, replacement) in hit.suggestions() {
                    if mode == "MachineApplicable" {
                        // Automatic suffix edits can only add or remove a separator.
                        let original = literal.text().iter().copied().filter(|&b| b != b'_');
                        assert!(original.eq(replacement.bytes().filter(|&b| b != b'_')));
                    }
                }
            });
        }
    }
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
        bytes: b"v1 workspace::expect_reason attribute expect => Review.\nv1 workspace::handwritten_allow attribute allow => Explain.",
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
        bytes: b"v1 workspace::extra attribute derive => Review.\nv1 workspace::expect_reason attribute expect => Review.\nv1 workspace::handwritten_allow attribute allow => Explain.",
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

// Preserve the value and the byte or C string prefix. Neither edit can introduce an escape.
fn quoted_body(source: &[u8]) -> (Option<u8>, &[u8]) {
    let first = source.iter().position(|&b| b == b'"').expect("opening quote");
    let last = source.iter().rposition(|&b| b == b'"').expect("closing quote");
    (
        source.first().copied().filter(|b| matches!(b, b'b' | b'c')),
        &source[first + 1..last],
    )
}

// The crate check runs every native group, `SourceChecks`, `AttributeChecks` and `types::Limits` on the input as a
// crate root with each rule on. Each finding names a pinned rule, keeps an effective level and lies in the file.
fn crate_check(bytes: &[u8]) {
    let input = rsc_lint::resolve::Input {
        edition: Edition::E2024,
        crates: &[],
        cfg: &|_: &str, _: Option<&str>| Some(false),
    };
    let facts = rsc_lint::resolve::Crate::read("lib.rs", &input, &mut |p: &str| (p == "lib.rs").then_some(bytes));
    if bytes.windows(12).any(|s| s == b"macro_rules!")
        && let Ok(view) = rsc_lint::resolve::expand::Expanded::read(
            "fuzz",
            "lib.rs",
            input,
            |p| (p == "lib.rs").then_some(bytes),
            || false,
        )
    {
        let expanded = view.facts();
        let (_, tree) = expanded.files().next().expect("root");
        for token in view.occurrences("lib.rs") {
            assert!(tree.source().get(token.range.clone()).is_some());
            assert!(bytes.get(token.span.range.clone()).is_some());
            assert_eq!(view.origin("lib.rs", token.range.start), Some(token));
        }
    }
    let config = rsc_lint::clippy::config::ClippyConfig::default();
    let package = Package {
        minor: u32::MAX,
        patch: 0,
        config: &config,
        crates: &[],
        macros: &[],
    };
    for (file, found) in check_crate(&facts, &package, |_| Level::Warn) {
        assert_eq!(file, 0);
        let Ok((level, hit)) = found else { continue };
        assert_ne!(level, Level::Allow);
        assert!(rsc_lint::catalog::clippy(hit.rule).is_some());
        assert!(bytes.get(hit.range.clone()).is_some());
        for (edit, _, _) in hit.edits() {
            assert!(bytes.get(edit).is_some());
        }
    }
}
