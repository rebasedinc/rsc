//! A physical range can contribute zero, one or several diagnostics after macro expansion.

use super::{source_finding, spelling, structure};
use rsc_lint::{
    Level::{Allow, Deny, Warn},
    clippy::{
        Decision, ItemError,
        ItemOrigin::{Caller, LocalExpansion, Unverified},
        NumericOptions, RulePolicy, SourceChecks, SourceItem, SourcePolicy,
    },
};
use rsc_syntax::{Edition, parse};
use std::collections::BTreeSet;

/// Repeated items must keep each distinct predicate for the same parameter.
/// Relocate all edits to the original file. Only the caller supplies an explicit receiver.
#[test]
fn signature_origins() {
    let src = b"emit!{impl A { fn f<T: Copy>(self: &Self) where T: Send, T: Sync {} }}";
    let tree = parse(src, Edition::E2024);
    let item = SourceItem::parse(1, &tree, 6..src.len() - 1).expect("implementation");
    let split = "clippy::multiple_bound_locations";
    let inline = "clippy::inline_trait_bounds";
    let receiver = "clippy::needless_arbitrary_self_type";
    let hits = item
        .check(
            &[Caller("src"), Caller("src"), LocalExpansion],
            256,
            |rule| [split, inline, receiver].contains(&rule),
            |_, _, _| Some(Deny),
        )
        .expect("verified occurrences");
    let actual: Vec<_> = hits
        .iter()
        .map(|h| {
            let m = &h.finding;
            (h.occurrence, h.level, m.rule, m.range.clone(), m.related.clone())
        })
        .collect();
    assert_eq!(
        actual,
        [
            (0, Deny, split, 20..21, Some((48..49, ""))),
            (0, Deny, split, 20..21, Some((57..58, ""))),
            (0, Deny, inline, 19..28, None),
            (0, Deny, receiver, 29..40, None),
            (2, Deny, split, 20..21, Some((48..49, ""))),
            (2, Deny, split, 20..21, Some((57..58, ""))),
            (2, Deny, inline, 19..28, None),
        ]
    );
    let edits: Vec<_> = hits.into_iter().flat_map(|h| h.finding.edits()).collect();
    let auto = "MachineApplicable";
    assert_eq!(
        edits,
        [
            (21..27, auto, String::new()),
            (64..64, auto, ", T: Copy".into()),
            (33..40, auto, String::new()),
            (29..29, auto, "&".into()),
            (21..27, auto, String::new()),
            (64..64, auto, ", T: Copy".into()),
        ]
    );
}

/// A bound and a tail precede both unit return types. Source order moves the outer return before the bound.
#[test]
fn unit_order() {
    let input = b"fn execute<F: Fn() -> ()>(f: F) -> () { f(); () }";
    let tree = parse(input, Edition::E2024);
    let item = SourceItem::parse(0, &tree, 0..input.len()).expect("complete function");
    let unit = "clippy::unused_unit";
    let bounds = "clippy::inline_trait_bounds";
    let hits = item
        .check(
            &[Caller("src")],
            256,
            |r| r == unit || r == bounds,
            |_, _, _| Some(Warn),
        )
        .expect("known origin");
    let positions = hits
        .into_iter()
        .map(|h| (h.finding.rule, h.finding.range))
        .collect::<Vec<_>>();
    assert_eq!(
        positions,
        [(bounds, 10..25), (unit, 45..47), (unit, 31..37), (unit, 18..24)]
    );
}

/// A forwarded doc comment becomes an outer attribute. Preserve the second CRLF and the declaration label.
/// A local expansion with the same original bytes must not repeat the warning.
#[test]
fn forwarded_comment() {
    let src = b"emit!{/// A\r\n   \r\npub fn f() {}}";
    let tree = parse(src, Edition::E2024);
    let item = SourceItem::parse(0, &tree, 6..src.len() - 1).expect("complete function");
    let [hit] = item
        .check(
            &[Caller("src"), LocalExpansion],
            64,
            |name| name.starts_with("clippy::empty_line_after_"),
            |_, _, _| Some(Warn),
        )
        .expect("known contexts")
        .try_into()
        .expect("one forwarded warning");
    let attr = "clippy::empty_line_after_outer_attr";
    assert_eq!(
        (hit.occurrence, hit.finding.rule, hit.finding.range.clone()),
        (0, attr, 6..16)
    );
    assert_eq!(
        hit.finding.related,
        Some((18..26, "the attribute applies to this function"))
    );
    assert_eq!(hit.finding.edits(), [(11..16, "MaybeIncorrect", String::new())]);
}

/// A forwarded literal keeps the file offsets of both delimiters and each expression edit.
/// Generated numbers and operators skip grouping checks. An unknown plain-string policy must block the whole item.
#[test]
fn literal_origins() {
    let src = r###"forward!{fn f(a: u32) { let _ = (1_23456, r##"abc"##, a + 1 << 2); }}"###;
    let tree = parse(src.as_bytes(), Edition::E2024);
    let item = SourceItem::parse(0, &tree, 9..src.len() - 1).expect("forwarded function");
    let number = src.find("1_23456").expect("number");
    let raw = src.find("r##").expect("raw string");
    let expr = src.find("a + 1").expect("shift");
    let plain = "clippy::needless_raw_strings";
    let hashes = "clippy::needless_raw_string_hashes";
    let selected = |name| [hashes, "clippy::large_digit_groups", "clippy::precedence"].contains(&name);
    let origins = [Caller("src"), LocalExpansion];
    let hits = item
        .check(&origins, 256, selected, |_, name, _| {
            Some(if name == plain { Allow } else { Warn })
        })
        .expect("known policy");
    let actual: Vec<_> = hits
        .into_iter()
        .map(|m| (m.occurrence, m.finding.rule, m.finding.edits()))
        .collect();
    let automatic = "MachineApplicable";
    let remove = vec![
        (raw + 1..raw + 3, automatic, String::new()),
        (raw + 8..raw + 10, automatic, String::new()),
    ];
    assert_eq!(
        actual,
        [
            (
                0,
                "clippy::large_digit_groups",
                vec![(number..number + 7, "MaybeIncorrect", "123_456".into())]
            ),
            (0, hashes, remove.clone()),
            (
                0,
                "clippy::precedence",
                vec![(expr..expr + 10, automatic, "(a + 1) << 2".into())]
            ),
            (1, hashes, remove),
        ]
    );
    assert_eq!(
        item.check(&origins, 256, selected, |_, name, _| (name != plain).then_some(Warn))
            .unwrap_err(),
        ItemError::Policy {
            occurrence: 0,
            rule: plain,
            site: raw
        }
    );
    let configured = item.with_literals(NumericOptions::default(), true);
    let [hit] = configured
        .check(
            &origins[..1],
            128,
            |n| n == hashes,
            |_, name, _| Some(if name == plain { Allow } else { Warn }),
        )
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(
        hit.finding.edits(),
        [
            (raw + 2..raw + 3, automatic, String::new()),
            (raw + 8..raw + 9, automatic, String::new()),
        ]
    );
}

/// A local macro can always return `Some`. Only the verified built-in can warn at the same spelling.
#[test]
fn environment_identity() {
    let src = r#"fn f() {
        let _ = option_env!("x").unwrap();
        macro_rules! option_env { ($s:literal) => { Some($s) } }
        let _ = option_env!("x").unwrap();
    }"#;
    let rule = "clippy::option_env_unwrap";
    let tree = parse(src.as_bytes(), Edition::E2024);
    let start = src.find("option_env!").unwrap();
    let mut pass = SourceChecks::default().select(|r| r == rule);
    let mut got = Vec::new();
    for node in tree.root().descendants() {
        pass.visit(
            node,
            |name, site| name == rule && site == start,
            |m| got.push((m.rule, m.range)),
        );
    }
    assert_eq!(got, [(rule, start..start + r#"option_env!("x").unwrap()"#.len())]);
}

// The caller expands before the generated module. Only the caller retains automatic parentheses edits.
pub(super) fn macro_contexts(
    tree: &rsc_syntax::SyntaxTree<'_>,
    include: impl Fn(&'static str) -> bool,
) -> Vec<spelling::Finding> {
    let source = spelling::SOURCE;
    let range = |start: &str, end: &str| {
        let a = source.find(start).expect("item start");
        a..a + source.get(a..).expect("item").find(end).expect("item end") + end.len()
    };
    let caller = range("pub fn forwarded(", "\n    }");
    let generated = range("pub mod generated {", "\n        }");
    let mut results = Vec::new();
    for (span, origin) in [(caller, Caller("src")), (generated, LocalExpansion)] {
        let item = SourceItem::parse(7, tree, span).expect("complete item");
        let hits = item
            .check(&[origin], 4096, &include, |_, _, _| Some(Warn))
            .expect("verified occurrence");
        results.extend(hits.into_iter().map(|hit| source_finding(hit.finding)));
    }
    results
}

/// Preserve field policy, directive offsets and both comment guards when a nested macro forwards the complete input.
#[test]
fn nested_forwarding() {
    let source = spelling::SOURCE;
    let start = source.find("pub mod items").expect("module");
    let end = source.find("\n\npub fn numbers").expect("end");
    let prefix = "macro_rules! inner { ($($i:item)*) => {$($i)*} }\nmacro_rules! outer { ($($i:item)*) => {inner!{$($i)*}} }\nouter!{\n";
    let text = format!("{prefix}{}\n}}", source.get(start..end).expect("both items"));
    let tree = parse(text.as_bytes(), Edition::E2024);
    let relocate = |at| prefix.len() + (at - start);
    let split = source.find("\n\npub fn expressions").expect("function");
    let mut actual = Vec::new();
    for r in [start..split, split + 2..end] {
        let item = SourceItem::parse(42, &tree, relocate(r.start)..relocate(r.end)).expect("forwarded item");
        let policy = SourcePolicy::read(item.tree(), 4096, |_| false).expect("local policy");
        let hits = item
            .check(
                &[Caller("crates/rsc-lint/tests/fixtures/stock")],
                4096,
                |_| true,
                |_, name, site| {
                    let entry = rsc_lint::catalog::clippy(name)?;
                    let rule = RulePolicy::new(entry.name, entry.groups, Warn, Warn);
                    match rule.at(&policy, 42, site)?.decision().1 {
                        Decision::Level(level) => Some(level),
                        Decision::Expect(_) => None,
                    }
                },
            )
            .expect("all occurrences");
        actual.extend(hits.into_iter().map(|hit| source_finding(hit.finding)));
    }
    let mut expected = structure::expected(true);
    for hit in &mut expected {
        hit.range = relocate(hit.range.start)..relocate(hit.range.end);
        for (edit, _, _) in &mut hit.edits {
            *edit = relocate(edit.start)..relocate(edit.end);
        }
    }
    assert_eq!(actual, expected);
}

/// Deduplicate only after policy. A repeated module needs both paths, even when it has only one export warning.
/// A trailing host separator must not duplicate the first warning.
/// Suppressing the first copy must leave the second one at the correct file and level.
#[test]
fn repeated_input() {
    let src = b"forward!{pub mod child { pub use core::fmt; }}";
    let tree = parse(src, Edition::E2021);
    let sep = std::path::MAIN_SEPARATOR;
    let same = format!("src/a{sep}");
    let paths = [Caller("src/a"), Caller("src/b"), Caller(&same)];
    for file in [11, 12] {
        let item = SourceItem::parse(file, &tree, 9..src.len() - 1).expect("macro input");
        let run = |levels: [_; 3]| {
            item.check(&paths, 4096, |_| true, |i, _, _| Some(levels[i]))
                .expect("both copies")
        };
        let hits = run([Warn, Warn, Warn]);
        let [a, export, b] = hits.as_slice() else {
            panic!("{hits:?}")
        };
        assert_eq!(
            (export.file, export.occurrence, export.finding.rule),
            (file, 0, "clippy::pub_use")
        );
        for (hit, name) in [(a, "a"), (b, "b")] {
            let help = format!(
                "move the contents of the module to `src/{name}{sep}child.rs` or `src/{name}{sep}child{sep}mod.rs`, and replace this with `pub mod child;`"
            );
            assert_eq!(
                hit.finding.advice.as_ref().map(|(_, s)| s.as_ref()),
                Some(help.as_str())
            );
        }
        let second = run([Allow, Deny, Allow]);
        let rows: Vec<_> = second
            .iter()
            .map(|m| (m.file, m.occurrence, m.level, m.finding.rule))
            .collect();
        assert_eq!(
            rows,
            [
                (file, 1, Deny, "clippy::inline_modules"),
                (file, 1, Deny, "clippy::pub_use")
            ]
        );
        assert_eq!(second[0].finding.advice, b.finding.advice);
    }
}

/// A macro can rename two imports in one statement. Deduplication must keep both messages at the shared range.
/// The self-import suggestion must name the original file bytes, even inside the macro definition.
#[test]
fn generated_imports() {
    let text = "macro_rules! m { () => { use std::{fmt::{self}, cell::UnsafeCell as Cell, mem::MaybeUninit as Buffer, cell::UnsafeCell as Slot}; } }";
    let tree = parse(text.as_bytes(), Edition::E2024);
    let span = text.find("use std").unwrap()..text.find(';').unwrap() + 1;
    let item = SourceItem::parse(4, &tree, span.clone()).unwrap();
    let hits = item
        .check(&[LocalExpansion; 2], 128, |_| true, |_, _, _| Some(Warn))
        .unwrap();
    let [first, second, third] = hits.as_slice() else {
        panic!("{hits:?}")
    };
    assert_eq!(first.finding.note, Some(spelling::IMPORT_NOTE));
    for (hit, alias) in [(second, "Cell"), (third, "Slot")] {
        assert_eq!(hit.finding.range, span);
        assert_eq!(
            hit.finding.message,
            format!("removed `unsafe` from the name of `UnsafeCell` in use as `{alias}`")
        );
    }
    let start = text.find("::{self}").unwrap();
    assert_eq!(
        hits.into_iter().next().unwrap().finding.edits(),
        [(start..start + 8, "MaybeIncorrect", String::new())]
    );
}

/// Automatic deletion must preserve public paths, imports inside functions and comments. A neighboring deletion remains valid.
/// Ambiguous expansion input and the 2015 edition must not reuse the permission for the same bytes.
#[test]
fn checked_import_deletions() {
    use rsc_lint::clippy::import_deletions;
    let text = "#![allow(unused_imports)]\nmod a { use core; pub use self::core::fmt; }\n\
        mod b { use std; fn f() { use self::std::fmt; } }\n\
        mod c { use /* reason */ std; }\nmod d { pub(crate) use core; }\n\
        mod e { #[allow(unused_imports)] use core; fn next() {} }\n";
    let start = text.find("pub(crate)").unwrap();
    let end = start + "pub(crate) use core;".len();
    let span = (start, end, end);
    let removals = |src: &str, edition| import_deletions(&parse(src.as_bytes(), edition));
    assert_eq!(removals(text, Edition::E2024), BTreeSet::from([span]));
    assert_eq!(removals(text, Edition::E2015), BTreeSet::new());
    for (src, range) in [
        ("use core;\n", (0, 9, 10)),
        ("use core;\r\n", (0, 9, 11)),
        (" use core;\n", (1, 10, 10)),
    ] {
        assert_eq!(removals(src, Edition::E2021), BTreeSet::from([range]));
    }
    for added in [
        "mod other;",
        "include!(\"more.rs\");",
        "use crate::d::core as dependency;",
    ] {
        assert_eq!(
            removals(&format!("{text}{added}"), Edition::E2021),
            BTreeSet::new(),
            "{added}"
        );
    }
}

/// An uncertain occurrence or missing level must invalidate earlier findings. Discarded inputs need no work.
/// Never compare an apparent item inside a comment, a partial token or a span that crosses two items.
#[test]
fn incomplete_facts() {
    let text = "/*pub use a;*/ xpub use b; pub use c; pub use d;";
    let tree = parse(text.as_bytes(), Edition::E2024);
    for r in [2..12, 16..26, 27..text.len(), 27..usize::MAX] {
        assert_eq!(
            SourceItem::parse(2, &tree, r.clone()).unwrap_err(),
            ItemError::InvalidItem(r)
        );
    }
    let item = SourceItem::parse(2, &tree, 27..37).expect("complete export");
    let paths = [Caller("src"), Caller("other")];
    let work = item.tree().root().descendants().count();
    let all = |_| true;
    let warn = |_, _, _| Some(Warn);
    assert_eq!(
        item.check(&[paths[0], Unverified], work, all, warn).unwrap_err(),
        ItemError::Origin(1)
    );
    assert_eq!(item.check(&paths, work, all, warn).unwrap_err(), ItemError::Work);
    assert_eq!(
        item.check(&paths, work * 2, all, |i, _, _| (i == 0).then_some(Warn))
            .unwrap_err(),
        ItemError::Policy {
            occurrence: 1,
            rule: "clippy::pub_use",
            site: 27
        }
    );
    assert!(item.check(&[], 0, all, warn).expect("discarded input").is_empty());
    assert!(
        item.check(&[LocalExpansion], 0, |n| n == "clippy::inline_modules", warn)
            .expect("skipped rule")
            .is_empty()
    );
}
