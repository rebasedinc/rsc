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

/// The pinned rule sums the marker widths of the open list items. A nested item's text column is not overindented,
/// and a lazy line gets the missing spaces. Before, each continuation with more than two spaces was overindented.
/// An item indented before its marker counts those spaces too. The forms come from async-broadcast 0.7.2 and
/// anyhow 1.0.105 (corpus runs 58 and 62).
#[test]
fn nested_doc_lists() {
    let source = "//! * outer item\n//!   text of the outer item\n//!   - nested item\n//!     text of the nested item\n//!       overindented text\n//!   lazy text\n//!\n//! 1. ordered item\n//!      overindented text\n//!\n//!   - indented item\n//!     text of the indented item\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Docs(None), |rule| {
        matches!(
            rule,
            "clippy::doc_lazy_continuation" | "clippy::doc_overindented_list_items"
        )
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| {
        let (rule, range) = (hit.finding.rule, hit.finding.range.clone());
        let edits: Vec<_> = hit
            .finding
            .edits()
            .into_iter()
            .map(|(at, _, text)| (at, text))
            .collect();
        (rule, range, edits)
    })
    .collect();
    let at = |text: &str| source.find(text).unwrap_or_default();
    let ordered = source.rfind("     overindented").unwrap_or_default();
    let (over, lazy) = (at("      overindented"), at("  lazy"));
    assert_eq!(
        rows,
        [
            (
                "clippy::doc_overindented_list_items",
                over..over + 6,
                vec![(over..over + 6, "    ".to_owned())]
            ),
            (
                "clippy::doc_lazy_continuation",
                lazy..lazy + 2,
                vec![(lazy + 2..lazy + 2, "  ".to_owned())]
            ),
            (
                "clippy::doc_overindented_list_items",
                ordered..ordered + 5,
                vec![(ordered..ordered + 5, "   ".to_owned())]
            ),
        ]
    );
}

/// The pinned rules skip `self.len() == 0` in the body of `is_empty`, a doctest with more than its `fn main`, and a
/// `#[test]` in a `no_run` block. Before, each one gave a finding (corpus run 59: aho-corasick, backtrace).
#[test]
fn pinned_doc_and_length_exceptions() {
    let source = "impl S {\n    fn is_empty(&self) -> bool {\n        self.len() == 0\n    }\n    fn other(&self) -> bool {\n        self.len() == 0\n    }\n}\n/// ```\n/// use std::fmt;\n/// fn main() {}\n/// ```\n///\n/// ```no_run\n/// #[test]\n/// fn t() {}\n/// ```\n///\n/// ```\n/// fn main() {\n/// }\n/// ```\npub fn f() {}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let selected = |rule: &str| {
        matches!(
            rule,
            "clippy::len_zero" | "clippy::needless_doctest_main" | "clippy::test_attr_in_doctest"
        )
    };
    let rows: Vec<_> = [Group::Booleans, Group::Docs(None)]
        .into_iter()
        .flat_map(|group| check(tree.root(), group, selected).expect("valid source"))
        .map(|hit| {
            (
                hit.finding.rule,
                source.get(hit.finding.range.clone()).unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("clippy::len_zero", "self.len() == 0"),
            ("clippy::needless_doctest_main", "fn main")
        ]
    );
}

/// A fence in a doc attribute opens a code block, and its `not(..)` twin is the same fence. The code is no prose.
/// Before, `doc_markdown` reported the words of the code (corpus run 62: encode_unicode, pbkdf2).
#[test]
fn fence_in_doc_attributes() {
    let source = "//! Text.\n//!\n#![cfg_attr(feature = \"std\", doc = \"```\")]\n#![cfg_attr(not(feature = \"std\"), doc = \"```ignore\")]\n//! use encode_unicode::{IterExt, StrExt};\n//! ```\n//!\n//! A word like hex_literal here.\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Docs(None), |rule| rule == "clippy::doc_markdown")
        .expect("valid source")
        .into_iter()
        .map(|hit| source.get(hit.finding.range).unwrap_or_default())
        .collect();
    assert_eq!(rows, ["hex_literal"]);
}
