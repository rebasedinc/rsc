//! Compare resolved Rust input, alternate editions and policy interactions against the pinned driver.
use super::{cases, source_finding, spelling::Finding};
use rsc_lint::clippy::verified::{Group, check};
use rsc_syntax::Edition;
use std::collections::BTreeSet;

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
            let mut rows = expected(true);
            if edition == Edition::E2024 {
                rows.retain(|h| !matches!(h.rule, "clippy::block_scrutinee" | "clippy::if_let_mutex"));
            }
            if let Some(rule) = selected {
                rows.retain(|h| h.rule == rule);
                isolated(rule, &mut rows);
            }
            let mut actual = hits.into_iter();
            for row in rows {
                let hit = actual.next().expect("missing expected diagnostic");
                let context = context(&row);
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

#[path = "../fixtures/locations.rs"]
mod locations;
use locations::{context, isolated};

/// Keep the resolved crate origin separate from a required import alias.
#[test]
fn imports() {
    compare(
        include_str!("../fixtures/stock/groups/imports/lib.rs"),
        Group::Imports {
            limit: 3,
            rename: ("std::collections::BTreeMap", "Map"),
        },
        cases::imports,
    );
}

/// Count identifier characters and retain original byte offsets after a multibyte literal.
#[test]
fn spelling() {
    compare(
        include_str!("../fixtures/stock/groups/spelling/lib.rs"),
        Group::Spelling {
            minimum: 2,
            nesting: 2,
            module: Some(("part", include_str!("../fixtures/stock/groups/spelling/part/mod.rs"))),
        },
        cases::spelling,
    );
}

/// A Unicode escape in a raw string would change its value. Preserve existing escapes in ordinary literals.
#[test]
fn literal_edits() {
    let input = "fn text(){let _ = r\"é\\n\"; let _ = '\u{2060}'; let _ = \"\u{ad}\\\\ó\"; let _ = \"\\u{e9}\";}";
    let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
    let group = Group::Spelling {
        minimum: 0,
        nesting: 0,
        module: None,
    };
    let ascii = "clippy::non_ascii_literal";
    let hidden = "clippy::invisible_characters";
    let hits = check(tree.root(), group, |r| r == ascii || r == hidden).expect("literal input");
    let actual = hits
        .into_iter()
        .map(|r| {
            let hit = r.finding;
            let rule = hit.rule;
            let range = hit.range.clone();
            let edits = hit
                .edits()
                .into_iter()
                .map(|(span, mode, text)| {
                    assert_eq!(span, range);
                    assert_eq!(mode, "MachineApplicable");
                    text
                })
                .collect::<Vec<_>>();
            (rule, edits)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            (ascii, vec![]),
            (hidden, vec![r"'\u{2060}'".to_owned()]),
            (ascii, vec![r"'\u{2060}'".to_owned()]),
            (hidden, vec![r#""\u{AD}\\ó""#.to_owned()]),
            (ascii, vec![r#""\u{ad}\\\u{f3}""#.to_owned()]),
        ]
    );
}

/// Preserve lifetime ties between inputs. Elision must retain every changed range.
#[test]
fn lifetimes() {
    compare(
        include_str!("../fixtures/stock/groups/lifetimes/lib.rs"),
        Group::Lifetimes,
        cases::lifetimes,
    );
}

/// Distinguish declared methods from defaults and derived implementations from manual ones.
#[test]
fn traits() {
    compare(
        include_str!("../fixtures/stock/groups/traits/lib.rs"),
        Group::Traits,
        cases::traits,
    );
}

/// Use effective visibility for documentation. A public receiver can remain unused.
#[test]
fn members() {
    compare(
        include_str!("../fixtures/stock/groups/members/lib.rs"),
        Group::Members,
        cases::members,
    );
}

/// Preserve condition and pattern locations. A block scrutinee depends on the edition.
#[test]
fn branches() {
    compare(
        include_str!("../fixtures/stock/groups/branches/lib.rs"),
        Group::Branches,
        cases::branches,
    );
}

/// An eager default must not introduce a call. A closure can extend a borrow of an outer binding.
#[test]
fn option_captures() {
    let input = b"fn fallback()->u32{1}
fn a(v:Option<u32>)->u32{if let Some(n)=v{n+2}else{fallback()}}
fn b(v:Option<u32>,x:u32)->u32{if let Some(n)=v{n+x}else{3}}
fn c(v:Option<u32>)->u32{if let Some(n)=v{n*2}else{3}}";
    let tree = rsc_syntax::parse(input, Edition::E2024);
    let hits = check(tree.root(), Group::Options, |r| r == "clippy::option_if_let_else").expect("resolved options");
    let edits = hits.into_iter().map(|h| h.finding.edits()).collect::<Vec<_>>();
    let start = input.len() - 1 - b"if let Some(n)=v{n*2}else{3}".len();
    assert_eq!(
        edits,
        [
            vec![],
            vec![],
            vec![(
                start..input.len() - 1,
                "MaybeIncorrect",
                "v.map_or(3, |n| n * 2)".to_owned()
            )]
        ]
    );
}

/// The question mark restriction suppresses a competing replacement under the grouped policy.
#[test]
fn options() {
    compare(
        include_str!("../fixtures/stock/groups/options/lib.rs"),
        Group::Options,
        cases::options,
    );
}

/// Keep integer widths and negated float comparisons separate. Check each related operation.
#[test]
fn arithmetic() {
    compare(
        include_str!("../fixtures/stock/groups/arithmetic/lib.rs"),
        Group::Arithmetic,
        cases::arithmetic,
    );
}

/// Track the order of assignments and the exact semicolon inside or outside a block.
#[test]
fn expressions() {
    compare(
        include_str!("../fixtures/stock/groups/expressions/lib.rs"),
        Group::Expressions,
        cases::expressions,
    );
}

/// Require the same key for entry changes and distinguish a read from a write.
#[test]
fn collections() {
    compare(
        include_str!("../fixtures/stock/groups/collections/lib.rs"),
        Group::Collections,
        cases::collections,
    );
}

/// Resolve module files before reporting duplicates. An include can reach the limit without exceeding it.
#[test]
fn modules() {
    compare(
        include_str!("../fixtures/stock/groups/modules/lib.rs"),
        Group::Modules {
            files: &[
                (
                    "tree/mod.rs",
                    include_str!("../fixtures/stock/groups/modules/tree/mod.rs"),
                ),
                ("other.rs", include_str!("../fixtures/stock/groups/modules/other.rs")),
                ("flat.rs", include_str!("../fixtures/stock/groups/modules/flat.rs")),
                ("text.txt", include_str!("../fixtures/stock/groups/modules/text.txt")),
                ("tiny.txt", include_str!("../fixtures/stock/groups/modules/tiny.txt")),
            ],
            limit: 16,
        },
        cases::modules,
    );
}

/// Only configured item identities can warn. Similar fields and methods must stay quiet.
#[test]
fn settings() {
    compare(
        include_str!("../fixtures/stock/groups/settings/lib.rs"),
        Group::Settings {
            disallowed: &[
                "std::ops::Range::start",
                "std::println",
                "std::iter::Iterator::sum",
                "std::collections::HashMap",
            ],
            minor: 56,
            complexity: 2,
        },
        cases::settings,
    );
}

/// Track values across suspension points. Rust 2024 shortens the lock lifetime in this case.
#[test]
fn futures() {
    compare(
        include_str!("../fixtures/stock/groups/async/lib.rs"),
        Group::Futures {
            sizes: &[("big", 2050)],
            limit: 128,
        },
        cases::futures,
    );
}

/// Separate bounded iteration from uncertain termination and inspect the hash receiver.
#[test]
fn iterators() {
    compare(
        include_str!("../fixtures/stock/groups/iterators/lib.rs"),
        Group::Iterators,
        cases::iterators,
    );
}

/// Check the compiler frame and array limits independently. Preserve both variant locations.
#[test]
fn layout() {
    compare(
        include_str!("../fixtures/stock/groups/layout/lib.rs"),
        Group::Layout {
            frames: &[("stack", 49160)],
            array: 1024,
            stack: 4096,
            by_value: 128,
            variant: 128,
        },
        cases::layout,
    );
}

/// Identify recursive calls and caller locations. Preserve the supplied macro definition ranges.
#[test]
fn flow() {
    compare(
        include_str!("../fixtures/stock/groups/flow/lib.rs"),
        Group::Flow(&[("println", 4531..4532), ("panic", 2260..2324), ("write", 21923..21969)]),
        cases::flow,
    );
}

/// Track the last use before removing a clone. A mutable method still needs its receiver.
#[test]
fn borrows() {
    compare(
        include_str!("../fixtures/stock/groups/borrows/lib.rs"),
        Group::Borrows,
        cases::borrows,
    );
}

/// A discarded length or another statement limits the finding to the call. Keep comments inside the block.
#[test]
fn length_blocks() {
    let input = "fn count(s:&std::ffi::CStr)->usize{
        unsafe{libc::strlen(s.as_ptr());}
        let _=unsafe{let _=1;libc::strlen(s.as_ptr())};
        unsafe{/* bytes */libc::strlen(s.as_ptr())}
    }";
    let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
    let hits = check(tree.root(), Group::Platform, |r| r == "clippy::strlen_on_c_strings").expect("C string input");
    let warnings = hits
        .into_iter()
        .map(|h| {
            let range = h.finding.range.clone();
            assert_eq!(h.finding.edits(), []);
            input.get(range).expect("length diagnostic on character boundaries")
        })
        .collect::<Vec<_>>();
    let call = "libc::strlen(s.as_ptr())";
    assert_eq!(warnings, [call, call, "unsafe{/* bytes */libc::strlen(s.as_ptr())}"]);
}

/// Use the resolved ABI and operand types. A safety comment applies to the following block.
#[test]
fn platform() {
    compare(
        include_str!("../fixtures/stock/groups/platform/lib.rs"),
        Group::Platform,
        cases::platform,
    );
}

/// Check the resolved dependency and derive origin. A safe implementation must stay quiet.
#[test]
fn external() {
    compare(
        include_str!("../fixtures/stock/groups/external/lib.rs"),
        Group::External,
        cases::external,
    );
}

/// Distinguish a discarded byte count from a complete write. Preserve method and argument ranges.
#[test]
fn standard() {
    compare(
        include_str!("../fixtures/stock/groups/standard/lib.rs"),
        Group::Standard,
        cases::standard,
    );
}

/// Use expansion references for the import list, including implicit macro references.
#[test]
fn macros() {
    compare(
        include_str!("../fixtures/stock/groups/macros/lib.rs"),
        Group::Macros(&["panic", "print"]),
        cases::macros,
    );
}

/// A valid alias suppresses only the rename requirement. The crate origin still needs a change.
#[test]
fn import_alias() {
    let group = Group::Imports {
        limit: 3,
        rename: ("std::collections::BTreeMap", "Map"),
    };
    for (alias, count) in [("Map", 1), ("Other", 2)] {
        let input = format!("use std::collections::BTreeMap as {alias};");
        let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
        let mut hits = check(tree.root(), group, |_| true).expect("valid import");
        assert_eq!(hits.len(), count);
        let origin = hits.pop().expect("crate origin").finding;
        assert_eq!(origin.rule, "clippy::std_instead_of_alloc");
        assert_eq!(
            origin.edits(),
            vec![(4..7, super::batches::MACHINE, "alloc".to_owned())]
        );
        if let Some(hit) = hits.pop() {
            assert_eq!(hit.finding.rule, "clippy::missing_enforced_import_renames");
            assert_eq!(
                hit.finding.edits(),
                vec![(
                    4..input.len() - 1,
                    super::batches::MACHINE,
                    "std::collections::BTreeMap as Map".to_owned()
                )]
            );
        }
    }
}

/// The character count determines the message. A lifetime prefix cannot count as a use.
#[test]
fn short_names() {
    let input = b"#![allow(unused)]\nfn check(){let x=1;let xy=2;let xyz=3;}\n";
    let tree = rsc_syntax::parse(input, Edition::E2024);
    let group = Group::Spelling {
        minimum: 2,
        nesting: 4,
        module: None,
    };
    let hits = check(tree.root(), group, |_| true).expect("valid names");
    let rows = hits
        .iter()
        .map(|h| (h.finding.range.clone(), h.finding.message.as_ref()))
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (33..34, "this identifier is 2 characters too short"),
            (41..43, "this identifier is 1 character too short")
        ]
    );
    let input = b"#![allow(unused)]\nfn keep<'a,'ab>(x:&'ab str,y:&'ab str)->&'ab str{if x.is_empty(){y}else{x}}\n";
    let tree = rsc_syntax::parse(input, Edition::E2024);
    let hits = check(tree.root(), Group::Lifetimes, |_| true).expect("valid lifetime names");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].finding.rule, "clippy::extra_unused_lifetimes");
    assert_eq!(hits[0].finding.range, 26..28);
}

/// The future limit includes equality. Frame, variant and argument limits exclude equality.
/// Never reuse a frame size from an earlier revision.
#[test]
fn size_limits() {
    let tree = rsc_syntax::parse(include_bytes!("../fixtures/stock/groups/async/lib.rs"), Edition::E2021);
    let group = Group::Futures {
        sizes: &[("big", 2050)],
        limit: 2050,
    };
    let hits = check(tree.root(), group, |r| r == "clippy::large_futures").expect("verified size");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].finding.range, 980..985);
    let tree = rsc_syntax::parse(include_bytes!("../fixtures/stock/groups/layout/lib.rs"), Edition::E2024);
    let group = Group::Layout {
        frames: &[("stack", 49160)],
        array: 16384,
        stack: 49160,
        by_value: 512,
        variant: 511,
    };
    let hits = check(tree.root(), group, |r| {
        matches!(
            r,
            "clippy::large_const_arrays"
                | "clippy::large_enum_variant"
                | "clippy::large_unopt_stack_frames"
                | "clippy::large_stack_arrays"
                | "clippy::large_types_passed_by_value"
        )
    })
    .expect("verified layout");
    assert!(hits.is_empty());
}
