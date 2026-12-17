//! Compare original coordinates and ordered changes. The stock sources contain close negative cases.
//! The declarations establish the identity of the direct standard operations in each group.

use super::{batches::MACHINE, corpus, source_finding, spelling::Finding};
use rsc_lint::clippy::verified::{Group, check};
use rsc_syntax::Edition;
use std::collections::BTreeSet;

// Disabling a competing selector can expose a warning or change a proposal.
fn isolated(rule: &str, expected: Vec<Finding>) -> Vec<Finding> {
    let mut rows: Vec<_> = expected.into_iter().filter(|h| h.rule == rule).collect();
    match rule {
        "clippy::manual_unwrap_or" => rows.push(Finding {
            rule: "clippy::manual_unwrap_or",
            range: 427..458,
            message: "this pattern reimplements `Option::unwrap_or`".into(),
            advice: None,
            related: None,
            edits: vec![(427..458, MACHINE, "v.unwrap_or(0)".into())],
        }),
        "clippy::string_add" => rows.insert(
            0,
            Finding {
                rule: "clippy::string_add",
                range: 70..75,
                message: "you added something to a string. Consider using `String::push_str()` instead".into(),
                advice: None,
                related: None,
                edits: vec![],
            },
        ),
        "clippy::must_use_candidate" => {
            for h in &mut rows {
                let start = h.range.start - "pub fn ".len();
                h.edits.push((start..start, MACHINE, "#[must_use]\n".into()));
            }
        }
        _ => {}
    }
    rows
}

fn compare(source: &str, group: Group<'_>, expected: fn(bool) -> Vec<Finding>) {
    let rules = expected(true).into_iter().map(|h| h.rule).collect::<BTreeSet<_>>();
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source.as_bytes(), edition);
        assert_eq!(tree.diagnostics(), &[]);
        for selected in std::iter::once(None)
            .chain(std::iter::once(Some("")))
            .chain(rules.iter().copied().map(Some))
        {
            let hits = check(tree.root(), group, |rule| selected.is_none_or(|r| r == rule)).expect("valid source");
            let rows = if let Some(rule) = selected {
                isolated(rule, expected(true))
            } else {
                expected(true)
            };
            let mut actual = hits.into_iter();
            for row in rows {
                let hit = actual.next().expect("missing expected diagnostic");
                let context = corpus::context(&row);
                assert_eq!(source_finding(hit.finding), row, "{edition:?} {selected:?}");
                assert_eq!((hit.included, hit.locations), context, "{row:?}");
            }
            assert!(
                actual.as_slice().is_empty(),
                "extra {selected:?} {:?}",
                actual.as_slice()
            );
        }
    }
}

/// Attribute and trait changes can move the start of a signature.
#[test]
fn signatures() {
    compare(
        include_str!("../fixtures/stock/signatures.rs"),
        Group::Signatures,
        corpus::signatures,
    );
}

/// Bindings in disjoint blocks must not inflate the single-letter count.
#[test]
fn bindings() {
    compare(
        include_str!("../fixtures/stock/bindings.rs"),
        Group::Bindings(4),
        corpus::bindings,
    );
}

/// A parenthesized operation can lose its outer range or warn twice.
#[test]
fn operators() {
    compare(
        include_str!("../fixtures/stock/operators.rs"),
        Group::Operators(u32::MAX),
        corpus::operators,
    );
}

/// Guards change which match simplifications apply.
#[test]
fn patterns() {
    compare(
        include_str!("../fixtures/stock/patterns.rs"),
        Group::Patterns,
        corpus::patterns,
    );
}

/// An iterator index can refer to a character or a byte.
#[test]
fn loops() {
    compare(include_str!("../fixtures/stock/loops.rs"), Group::Loops, corpus::loops);
}

/// Nested macro tokens have offsets relative to their own group.
#[test]
fn format() {
    compare(
        include_str!("../fixtures/stock/format.rs"),
        Group::Format,
        corpus::format,
    );
}

/// An included file can also compile as source. Withhold all changes to that file.
#[test]
fn docs() {
    compare(
        include_str!("../fixtures/stock/docs.rs"),
        Group::Docs(Some(("bindings.rs", include_str!("../fixtures/stock/bindings.rs")))),
        corpus::docs,
    );
}

/// A rotation must cover the width of one operand.
#[test]
fn numbers() {
    compare(
        include_str!("../fixtures/stock/numbers.rs"),
        Group::Numbers,
        corpus::numbers,
    );
}

/// An identical branch and a repeated condition have different secondary spans.
#[test]
fn booleans() {
    compare(
        include_str!("../fixtures/stock/booleans.rs"),
        Group::Booleans,
        corpus::booleans,
    );
}

/// Only a loop range permits the inclusive bound changes here.
#[test]
fn spans() {
    compare(include_str!("../fixtures/stock/spans.rs"), Group::Spans, corpus::spans);
}

/// A previous binding can be a parameter or a local declaration.
#[test]
fn statements() {
    compare(
        include_str!("../fixtures/stock/statements.rs"),
        Group::Statements,
        corpus::statements,
    );
}

/// Allocation changes depend on the subsequent use and the target type.
#[test]
fn storage() {
    compare(
        include_str!("../fixtures/stock/storage.rs"),
        Group::Storage,
        corpus::storage,
    );
}

/// Exports protect names. Private constructors still depend on field order.
#[test]
fn definitions() {
    compare(
        include_str!("../fixtures/stock/definitions.rs"),
        Group::Definitions,
        corpus::definitions,
    );
}

/// An assignment can suppress the warning on its addition.
#[test]
fn strings() {
    compare(
        include_str!("../fixtures/stock/strings.rs"),
        Group::Strings,
        corpus::strings,
    );
}

/// Unknown identities cannot justify a warning. A replacement must keep the comment on the operand.
#[test]
fn resolution_and_comments() {
    let source = b"fn change(flag:bool){ let _=flag /* keep */ == true; }";
    let tree = rsc_syntax::parse(source, Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    assert!(check(tree.root(), Group::Unknown, |_| true).expect("valid").is_empty());
    let mut hits = check(tree.root(), Group::Booleans, |_| true).expect("valid");
    assert_eq!(hits.len(), 1);
    let hit = hits.pop().expect("comparison").finding;
    assert_eq!(hit.rule, "clippy::bool_comparison");
    assert!(hit.edits().is_empty());
}

/// The package limit counts visible names. Leaking a sibling scope or counting a shadow changes the spans.
#[test]
fn binding_thresholds() {
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(include_bytes!("../fixtures/stock/bindings.rs"), edition);
        let names = |limit| {
            check(tree.root(), Group::Bindings(limit), |rule| {
                rule == "clippy::many_single_char_names"
            })
            .expect("valid bindings")
            .into_iter()
            .map(|hit| {
                std::iter::once(hit.finding.range.start)
                    .chain(hit.locations.into_iter().map(|r| r.start))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
        };
        assert_eq!(
            names(3),
            [
                vec![28, 35, 42, 59, 74, 89, 104],
                vec![201, 207, 225, 236],
                vec![201, 207, 255, 266]
            ]
        );
        assert!(names(7).is_empty());
    }
}

/// A source comment also forms a paragraph in an included file. Preserve its own byte range and suppress edits.
#[test]
fn included_paragraphs() {
    let source = br#"#[doc = include_str!("more.rs")] pub struct More;"#;
    let text = "// Renamed input\n\n// Done.\n\n// Last\n";
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source, edition);
        assert_eq!(tree.diagnostics(), &[]);
        let reports = check(tree.root(), Group::Docs(Some(("more.rs", text))), |rule| {
            rule == "clippy::doc_paragraphs_missing_punctuation"
        })
        .expect("valid source");
        let spans = reports
            .into_iter()
            .map(|hit| {
                assert!(hit.included);
                let span = hit.finding.range.clone();
                assert!(hit.finding.edits().is_empty());
                span
            })
            .collect::<Vec<_>>();
        assert_eq!(spans, [16..16, 35..35]);
    }
}
