//! Compare resolved Rust input, alternate editions and policy interactions against the pinned driver.
use super::{cases, same, source_finding, spelling::Finding};
use rsc_lint::clippy::config::ClippyConfig;
use rsc_lint::clippy::verified::{Group, check, check_configured};
use rsc_syntax::Edition;
use std::collections::BTreeSet;

fn compare(source: &str, group: Group<'_>, expected: fn(bool) -> Vec<Finding>) {
    configured(source, group, expected, &ClippyConfig::default());
}

/// Compare a stock source that the driver checked with a `clippy.toml`.
fn configured(source: &str, group: Group<'_>, expected: fn(bool) -> Vec<Finding>, config: &ClippyConfig) {
    let rules = expected(true).into_iter().map(|h| h.rule).collect::<BTreeSet<_>>();
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source.as_bytes(), edition);
        assert_eq!(tree.diagnostics(), &[]);
        for selected in std::iter::once(None)
            .chain(std::iter::once(Some("")))
            .chain(rules.iter().copied().map(Some))
        {
            // The level of `implicit_return` changes the edit of another rule. The driver run turns only the rules of the
            // table on.
            let style = "clippy::implicit_return";
            let hits = check_configured(
                tree.root(),
                group,
                |rule| selected.map_or_else(|| rule != style || rules.contains(rule), |r| r == rule),
                None,
                config,
            )
            .expect("valid source");
            let mut rows = expected(true);
            if edition == Edition::E2024 {
                rows.retain(|h| !matches!(h.rule, "clippy::block_scrutinee" | "clippy::if_let_mutex"));
            }
            if let Some(rule) = selected {
                rows.retain(|h| h.rule == rule);
                isolated(rule, &mut rows);
            } else {
                // With each rule on, Clippy leaves a `ref` pattern to `ref_patterns`.
                rows.retain(|h| h.rule != "clippy::toplevel_ref_arg");
            }
            let actual = hits
                .into_iter()
                .map(|h| (source_finding(h.finding), (h.included, h.locations)));
            let rows = rows.into_iter().map(|row| {
                let context = context(&row);
                (row, context)
            });
            same(actual.collect(), rows.collect(), &format!("{edition:?} {selected:?}"));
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
            crates: &[],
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
            allowed: &[],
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
        allowed: &[],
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

/// Clippy proposes `map_or_else` with the function name for a default that is a call, and `map_or` for a literal.
/// A call in `map_or` runs when the option holds a value. The edit puts single spaces around a binary operator.
#[test]
fn option_captures() {
    let input = b"fn fallback()->u32{1}
fn a(v:Option<u32>)->u32{if let Some(n)=v{n+2}else{fallback()}}
fn b(v:Option<u32>,x:u32)->u32{if let Some(n)=v{n+x}else{3}}
fn c(v:Option<u32>)->u32{if let Some(n)=v{n*2}else{3}}";
    assert_eq!(
        replacements(input, Group::Options, "clippy::option_if_let_else"),
        [
            "v.map_or_else(fallback, |n| n + 2)",
            "v.map_or(3, |n| n + x)",
            "v.map_or(3, |n| n * 2)"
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
        Group::Arithmetic(u32::MAX),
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
            braces: &[("print", '{')],
            ordering: &["enum"],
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
            held: &["std::string::String"],
        },
        cases::futures,
    );
}

/// Separate bounded iteration from uncertain termination and inspect the hash receiver.
#[test]
fn iterators() {
    compare(
        include_str!("../fixtures/stock/groups/iterators/lib.rs"),
        Group::Iterators(u32::MAX),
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
/// `undocumented_may_panic_call` needs the `may-panic-functions` list of the fixture's `clippy.toml`. Without it the
/// pinned rule reports nothing (corpus run 102: arrow gave three wrong warnings for `Option::unwrap`).
#[test]
fn flow() {
    let source = include_str!("../fixtures/stock/groups/flow/lib.rs");
    let group = Group::Flow(&[("println", 4531..4532), ("panic", 2260..2324), ("write", 21923..21969)]);
    let (config, problems) = ClippyConfig::read(include_bytes!("../fixtures/stock/groups/flow/clippy.toml"));
    assert!(problems.is_empty(), "{problems:?}");
    configured(source, group, cases::flow, &config);
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rule = "clippy::undocumented_may_panic_call";
    assert!(
        check(tree.root(), group, |r| r == rule)
            .expect("valid source")
            .is_empty()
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
        Group::Standard(u32::MAX),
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
        crates: &[],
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
/// The package list of permitted short names removes a finding. The default list of Clippy holds `x`.
#[test]
fn short_names() {
    let input = b"#![allow(unused)]\nfn check(){let x=1;let xy=2;let xyz=3;}\n";
    let tree = rsc_syntax::parse(input, Edition::E2024);
    let group = Group::Spelling {
        minimum: 2,
        nesting: 4,
        module: None,
        allowed: &[],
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
    let group = Group::Spelling {
        minimum: 2,
        nesting: 4,
        module: None,
        allowed: &["i", "j", "x", "y", "z", "w", "n"],
    };
    let hits = check(tree.root(), group, |_| true).expect("valid names");
    let rows = hits
        .iter()
        .map(|h| (h.finding.range.clone(), h.finding.message.as_ref()))
        .collect::<Vec<_>>();
    assert_eq!(rows, [(41..43, "this identifier is 1 character too short")]);
    let input = b"#![allow(unused)]\nfn keep<'a,'ab>(x:&'ab str,y:&'ab str)->&'ab str{if x.is_empty(){y}else{x}}\n";
    let tree = rsc_syntax::parse(input, Edition::E2024);
    let hits = check(tree.root(), Group::Lifetimes, |_| true).expect("valid lifetime names");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].finding.rule, "clippy::extra_unused_lifetimes");
    assert_eq!(hits[0].finding.range, 26..28);
}

/// Clippy reports `v.iter()` in a loop when a loop over `&v` gives the same items. That needs the type of `v`.
/// The file shows it for a vector parameter. bindgen calls `iter` on a method result of its own type.
/// A finding there proposes `&c.tokens()`, which is no iterator.
/// A shared reference is `Copy`, so the pinned driver proposes the bare name. It gives `&mut Vec<u8>` no finding.
#[test]
fn loop_receivers() {
    let input = b"fn a(v: Vec<u8>) { for x in v.iter() { drop(x); } }
struct C;
impl C { fn b(&self, c: &C) { for t in c.tokens().iter() { drop(t); } } }
fn d(a: &[u8], b: &mut Vec<u8>, d: &Vec<u8>) { for x in a.iter() { drop(x); } for x in b.iter() { drop(x); } for x in d.iter() { drop(x); } }";
    assert_eq!(
        replacements(input, Group::Loops, "clippy::explicit_iter_loop"),
        ["&v", "a", "d"]
    );
}

/// Four loop rules that are on by default need the exits of the loop body.
/// `never_loop` and `explicit_counter_loop` stay silent when a `continue` starts the next pass.
/// `for_unbounded_range` stays silent when a `break` or a `return` can leave the loop.
/// `explicit_counter_loop` also needs the `let` in the block of the loop and no use of the counter after it, nor
/// between the `let` and the loop (smallvec).
/// `for_kv_map` needs a reference to a `HashMap` or a `BTreeMap`. The pinned driver gives an owned map no finding.
#[test]
fn loop_exits() {
    let input = b"fn a(v: Vec<u8>) { for x in v { drop(x); break; } }
fn b(v: Vec<u8>) { for x in v { if x > 1 { continue; } drop(x); break; } }
fn c() { for i in 0.. { drop(i); } }
fn d() { for i in 0.. { if i > 9 { break; } } }
fn e(n: u8) { for i in n.. { drop(i); } }
fn f(v: Vec<u8>) { let mut n = 0; for x in v { drop((x, n)); n += 1; } }
fn g(v: Vec<u8>) -> usize { let mut n = 0; for x in v { drop(x); n += 1; } n }
fn h(v: Vec<u8>) { let mut n = 0; for x in v { if x > 1 { continue; } drop((x, n)); n += 1; } }
fn i(m: &HashMap<u8, u8>) { for (k, _) in m { drop(k); } }
fn j(m: HashMap<u8, u8>) { for (k, _) in m { drop(k); } }
fn k(m: &mut BTreeMap<u8, u8>) { for (_, v) in m { *v = 1; } }
fn l(v: Vec<u8>) { for x in v { for y in 0..x { if y > 1 { continue; } } break; } }
fn m() { for i in 0.. { for j in 0..i { if j > 1 { break; } } } }
fn n(v: Vec<u8>, w: Vec<u8>) { let mut c = 0; for x in w { drop(x); c += 1; } for x in v { drop((x, c)); c += 1; } }";
    let lines = |rule: &str| {
        let found = by_line(input, Group::Loops, rule);
        found.into_iter().map(|(line, _)| line).collect::<Vec<_>>()
    };
    assert_eq!(lines("clippy::never_loop"), [0, 11]);
    assert_eq!(lines("clippy::for_unbounded_range"), [2, 4, 12]);
    assert_eq!(lines("clippy::explicit_counter_loop"), [5]);
    // An owned vector parameter gives `into_iter`, as in the pinned driver.
    assert_eq!(
        replacements(input, Group::Loops, "clippy::never_loop"),
        ["if let Some(x) = v.into_iter().next() ; "; 2]
    );
    assert_eq!(
        replacements(input, Group::Loops, "clippy::explicit_counter_loop"),
        ["for (n, x) in v.into_iter().enumerate()"]
    );
    assert_eq!(
        replacements(input, Group::Loops, "clippy::for_kv_map"),
        ["k ; m.keys()", "v ; m.values_mut()"]
    );
    assert_eq!(
        replacements(input, Group::Loops, "clippy::for_unbounded_range"),
        ["", "=u8::MAX", ""]
    );
}

/// Four more loop rules that are on by default follow the conditions of the pinned driver.
/// `while_let_loop` needs two arms without a guard, and a `break` arm that matches each other value.
/// A `Result` gives no finding, because `Err(_)` does not match each other value.
/// `single_element_loop` needs a body that is not empty and has no `break` or `continue`.
/// `manual_flatten` needs an inner pattern that matches each value and no use of the element in the body.
/// `needless_range_loop` gives no finding when the body also uses the container without the index.
#[test]
fn loop_conditions() {
    let input = b"fn a(mut v: Vec<u8>) { loop { match v.pop() { Some(x) => drop(x), None => break } } }
fn b(mut v: Vec<Result<u8, u8>>) { loop { match v.pop().unwrap() { Ok(x) => drop(x), Err(_) => break } } }
fn c(mut v: Vec<u8>) { loop { match v.pop() { Some(x) if x > 1 => drop(x), _ => break } } }
fn d(x: u8) { for y in [x] { drop(y); } }
fn e(x: u8) { for y in [x] { if y > 1 { break; } } }
fn f(x: u8) { for y in [x] {} }
fn g(v: Vec<Option<u8>>) { for x in v { if let Some(y) = x { drop(y); } } }
fn h(v: Vec<Option<u8>>) { for x in v { if let Some(y) = x { drop((y, x)); } } }
fn i(v: Vec<Option<u8>>) { for x in v { if let Some(1) = x { drop(x); } } }
fn j(v: &[u8]) { for i in 0..v.len() { drop(v[i]); } }
fn k(v: &[u8]) { for i in 0..v.len() { drop((v[i], v.len())); } }";
    let lines = |rule: &str| {
        let found = by_line(input, Group::Loops, rule);
        found.into_iter().map(|(line, _)| line).collect::<Vec<_>>()
    };
    assert_eq!(lines("clippy::while_let_loop"), [0]);
    assert_eq!(lines("clippy::single_element_loop"), [3]);
    assert_eq!(lines("clippy::manual_flatten"), [6]);
    assert_eq!(lines("clippy::needless_range_loop"), [9]);
}

/// `drop_non_drop` and `forget_non_drop` need a struct that is not `Copy` and has no destructor and no field with one.
/// `drop` also needs a struct without `#[must_use]` and a call that is not the body of a match arm.
/// A finding on `B` would tell the user that dropping a `String` does nothing.
#[test]
fn drop_types() {
    let input = b"struct A { a: u8 }
struct B { b: String }
#[derive(Clone, Copy)]
struct C { c: u8 }
struct D { d: u8 }
impl Drop for D { fn drop(&mut self) {} }
struct F(u8);
fn a() { drop(A { a: 1 }); }
fn b() { drop(B { b: String::new() }); }
fn c() { drop(C { c: 1 }); }
fn d() { drop(D { d: 1 }); }
fn f(x: u8) { match x { 0 => drop(F(1)), _ => {} } }
fn g() { drop(F(1)); }
fn h() { std::mem::forget(A { a: 1 }); }
fn i() { std::mem::forget(B { b: String::new() }); }";
    let lines = |rule: &str| {
        let found = by_line(input, Group::Storage, rule);
        found.into_iter().map(|(line, _)| line).collect::<Vec<_>>()
    };
    assert_eq!(lines("clippy::drop_non_drop"), [7, 12]);
    assert_eq!(lines("clippy::forget_non_drop"), [13]);
}

/// `cognitive_complexity` follows the score of the pinned rule. A `?` adds a branch and a return.
/// A function that returns a `Result` takes each return off the score. Each other function takes off half of them.
/// The score counts a `match` with two or more arms once, and each guard once.
#[test]
fn complexity_scores() {
    let input = b"fn a(x: Option<u8>) -> Option<u8> { let y = x?; if y > 1 { return None; } Some(y) }
fn b(x: Result<u8, ()>) -> Result<u8, ()> { let y = x?; if y > 1 { return Err(()); } Ok(y) }
fn c(v: Vec<u8>) { for x in v { match x { 0 => {} 1 if x > 0 => {} _ => {} } } }
fn d(v: Vec<u8>) { for x in v { info!(\"{x}\"); } }";
    let group = Group::Settings {
        disallowed: &[],
        complexity: 0,
    };
    let score = |n: u8| format!("the function has a cognitive complexity of ({n}/0)");
    assert_eq!(
        by_line(input, group, "clippy::cognitive_complexity"),
        [(0, score(2)), (1, score(1)), (2, score(4))]
    );
}

/// `absolute_paths` counts the segments of a path through the root of a crate, as the pinned rule does.
/// The variant of an enum and the item of a trait add no segment. Before an associated function, Clippy reports the
/// path of the type. A local module and a `use` keep their paths. The package names its external crates.
#[test]
fn absolute_path_forms() {
    let input = b"mod m { pub mod n { pub fn f() {} } }
fn a() { std::fs::remove_file(\"x\").ok(); }
fn b() -> std::cmp::Ordering { std::cmp::Ordering::Less }
fn c() -> String { std::string::String::new() }
fn d() -> String { std::default::Default::default() }
fn e() { m::n::f(); crate::m::n::f(); }
fn g() -> ::std::convert::Infallible { loop {} }
fn h() -> cexpr::token::Token { todo!() }
use std::collections::HashMap;";
    let group = Group::Imports {
        limit: 2,
        rename: ("", ""),
        crates: &["cexpr"],
    };
    let tree = rsc_syntax::parse(input, Edition::E2021);
    let found = check(tree.root(), group, |r| r == "clippy::absolute_paths").expect("valid source");
    let texts: Vec<_> = found
        .iter()
        .map(|h| String::from_utf8_lossy(&input[h.finding.range.clone()]).into_owned())
        .collect();
    assert_eq!(
        texts,
        [
            "std::fs::remove_file",
            "std::cmp::Ordering",
            "std::cmp::Ordering::Less",
            "std::string::String",
            "std::default::Default::default",
            "crate::m::n::f",
            "::std::convert::Infallible",
            "cexpr::token::Token"
        ]
    );
}

/// `use_self` reports the name of the implemented type in each member of an implementation without generics.
/// The name in a generic argument counts too. An inner item keeps the name. The trait of a trait implementation is no
/// self type.
/// A trait of the file that names the type in a signature fixes that signature in the implementation.
/// A tuple variant that no call follows is a function value without the type `Self`, so it keeps its name (toml_edit).
#[test]
fn use_self_paths() {
    let input = b"struct P { x: u8 }
enum E { A, B }
trait T { fn t(&self) -> P; }
impl P { fn new() -> P { P { x: 0 } } fn v() -> Vec<P> { Vec::new() } fn d() -> P { P::new() } }
impl E { fn f(&self) -> u8 { match self { E::A => 1, E::B => 2 } } }
impl Default for P { fn default() -> P { Self::new() } }
impl std::fmt::Display for P { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { std::fmt::Display::fmt(&self.x, f) } }
impl T for P { fn t(&self) -> P { P::new() } }
impl P { fn g() { struct Q; impl Q { fn q() -> Q { Q } } } }
enum V { A(u8), B }
impl V { fn m(o: Option<u8>) -> Option<V> { o.map(V::A) } }
impl V { fn n() -> V { V::A(1) } }
impl V { fn p(&self) -> u8 { match self { V::A(x) => *x, V::B => 0 } } }";
    let group = Group::Imports {
        limit: 2,
        rename: ("", ""),
        crates: &[],
    };
    let found = by_line(input, group, "clippy::use_self");
    assert_eq!(
        found.into_iter().map(|(line, _)| line).collect::<Vec<_>>(),
        [3, 3, 3, 3, 3, 4, 4, 5, 7, 8, 8, 10, 11, 11, 12, 12]
    );
}

/// Nine rules that are on by default follow the conditions of the pinned driver. A finding on a form that Clippy
/// accepts would fail a build that passes with Clippy. A wrong edit would change the meaning of the code.
#[test]
fn default_rule_conditions() {
    let lines = |input: &[u8], group: Group<'_>, rule: &str| {
        let found = by_line(input, group, rule);
        found.into_iter().map(|(line, _)| line).collect::<Vec<_>>()
    };
    // `ref mut` gives `&mut`, a declared type stays, and an operation needs parentheses after `&`.
    let input = b"fn a(v: u8) -> u8 { let ref x = v; *x }
fn b(mut v: u8) -> u8 { let ref mut x = v; *x += 1; *x }
fn c(v: u8) -> u8 { let ref x: u8 = v; *x }
fn d(a: u8, b: u8) -> u8 { let ref x = a + b; *x }
fn e(ref x: u8) -> u8 { *x }";
    assert_eq!(
        replacements(input, Group::Borrows, "clippy::toplevel_ref_arg"),
        [
            "let x = &v;",
            "let x = &mut v;",
            "let x: &u8 = &v;",
            "let x = &(a + b);",
            ""
        ]
    );
    // The guard of a lock takes no buffer. A child that a binding keeps can still be waited for.
    // The compared value of a pattern must be the parameter of the closure.
    let input = b"fn a(l: &RwLock<u8>) { l.read().unwrap(); }
fn b(mut f: std::fs::File, buf: &mut [u8]) { use std::io::Read; f.read(buf).unwrap(); }
fn c() { std::process::Command::new(\"true\").spawn().unwrap(); }
fn d() { let mut c = std::process::Command::new(\"true\").spawn().unwrap(); c.wait().unwrap(); }
fn e(s: &str, x: char) -> usize { s.split(|c: char| x == 'a' || x == 'b').count() }
fn f(s: &str) -> usize { s.split(|c| c == 'a' || c == 'b').count() }";
    assert_eq!(lines(input, Group::Standard(u32::MAX), "clippy::unused_io_amount"), [1]);
    assert_eq!(lines(input, Group::Standard(u32::MAX), "clippy::zombie_processes"), [2]);
    assert_eq!(
        lines(
            input,
            Group::Standard(u32::MAX),
            "clippy::manual_pattern_char_comparison"
        ),
        [5]
    );
    // Clippy reports a guard of `parking_lot`, a `RefCell` guard and a type of the package setting only.
    let input = b"fn a(m: &std::sync::Mutex<u8>) { let _ = m.lock(); }
fn b(f: &std::fs::File) { let _ = f.lock(); }
fn c() { let m = parking_lot::Mutex::new(1); let _ = m.lock(); }
async fn y() {}
async fn d(c: &String) -> usize { let r: &str = c.borrow(); y().await; r.len() }
async fn e(c: &RefCell<u8>) -> u8 { let r = c.borrow(); y().await; *r }
async fn f() -> usize { let s = String::new(); y().await; s.len() }";
    let group = Group::Futures {
        sizes: &[],
        limit: 16_384,
        held: &[],
    };
    assert_eq!(lines(input, group, "clippy::let_underscore_lock"), [2]);
    assert_eq!(lines(input, group, "clippy::await_holding_"), [5]);
    // An operator trait with one binary operator of another trait. A second operator, also `-` before a value,
    // makes the method too complex for the rule.
    let input = b"impl Add for V { type Output = V; fn add(self, o: V) -> V { V(self.0 - o.0) } }
impl Sub for V { type Output = V; fn sub(self, o: V) -> V { V(self.0 - o.0 + 0) } }
impl Mul for V { type Output = V; fn mul(self, o: V) -> V { V(-self.0 * o.0) } }
impl AddAssign for V { fn add_assign(&mut self, o: V) { self.0 -= o.0; } }
impl std::ops::Div for V { type Output = V; fn div(self, o: V) -> V { V(self.0 * o.0) } }";
    assert_eq!(
        by_line(input, Group::Flow(&[]), "clippy::suspicious_"),
        [
            (0, "suspicious use of `-` in `Add` impl"),
            (3, "suspicious use of `-` in `AddAssign` impl"),
            (4, "suspicious use of `*` in `Div` impl")
        ]
        .map(|(line, message)| (line, message.to_owned()))
    );
}

/// `arbitrary_source_item_ordering` follows the pinned rule with the default settings of Clippy.
/// A module holds modules, `use`, macros, constants and statics, types and implementations, then functions.
/// The members of an item stand in alphabetical order, and associated items as `const`, `type` and `fn`.
/// `#[repr]` keeps the order of the fields. A test item is not part of the build.
#[test]
fn item_order() {
    let input = b"fn f() {}
struct A { b: u8, a: u8 }
#[repr(C)]
struct R { b: u8, a: u8 }
trait Tr { fn b(&self); fn a(&self); const C: u8; }
impl A { fn new() {} fn get(&self) {} }
const Z: u8 = 1;
#[cfg(test)]
fn t() {}
fn h() {}";
    let group = Group::Modules {
        files: &[],
        limit: 16,
        braces: &[],
        ordering: &["enum", "impl", "module", "struct", "trait"],
    };
    let grouping = "incorrect ordering of items (module item groupings specify another order)";
    let alphabetical = "incorrect ordering of items (must be alphabetically ordered)";
    let kinds = "incorrect ordering of trait items (defined order: [Const, Type, Fn])";
    assert_eq!(
        by_line(input, group, "clippy::arbitrary_source_item_ordering"),
        [
            (1, grouping),
            (1, alphabetical),
            (4, alphabetical),
            (4, kinds),
            (5, alphabetical),
            (6, grouping)
        ]
        .map(|(line, message)| (line, message.to_owned()))
    );
}

/// Four operator rules propose a method that a minimum Rust version below 1.87, 1.73, 1.85 and 1.97 lacks.
/// The edit then fails to compile. bindgen 0.73.2 states Rust 1.71 and has `size % next_align == 0`.
/// The pinned driver needs unsigned operands for `is_multiple_of` and `div_ceil`, and a divisor that is no literal.
#[test]
fn operator_versions() {
    let input = b"fn a(a: u32, b: u32) -> bool { a % b == 0 }
fn b(a: u32, b: &u32) -> bool { 0 < a % b }
fn c(a: u32, b: u32) -> bool { a % (b + 1) != 0 }
fn d(a: i32, b: i32) -> bool { a % b == 0 }
fn e(a: u32) -> bool { a % 4 == 0 }
fn f(a: u32) -> u32 { (a + 7) / 8 }
fn g(a: i32) -> i32 { (a + 7) / 8 }
fn h(a: u32) -> u32 { a & a.wrapping_neg() }
fn i(a: u32, b: u32) -> u32 { (a + b) / 2 }
fn j(a: i32, b: i32) -> i32 { (a + b) / 2 }
fn k(a: usize, b: usize) -> bool { (a + 1) % b == 0 }
fn l(a: u32) -> u32 { (7 + a) / 8 }
fn m(a: u32, b: u32) -> bool { a % b == 0u32 }";
    let edits = |minor| replacements(input, Group::Operators(minor), "clippy::manual_");
    assert_eq!(
        edits(u32::MAX),
        [
            "a.is_multiple_of(b)",
            "!a.is_multiple_of(*b)",
            "!a.is_multiple_of(b + 1)",
            "a.div_ceil(8)",
            "a.isolate_lowest_one()",
            "u32::midpoint(a, b)",
            "i32::midpoint(a, b)",
            "(a + 1).is_multiple_of(b)",
            "a.div_ceil(8)",
            "a.is_multiple_of(b)"
        ]
    );
    assert_eq!(edits(86), ["a.div_ceil(8)", "u32::midpoint(a, b)", "a.div_ceil(8)"]);
    assert!(edits(72).is_empty());
}

/// Six rules that are on by default gave a finding in bindgen 0.73.2 where Clippy gives none.
/// Each first line holds a form that Clippy reports. Each other line holds the form of bindgen.
/// A finding on such a line fails a build that passes with Clippy.
#[test]
fn default_rule_forms() {
    let lines = |input: &[u8], group: Group<'_>, rule: &str| {
        let found = by_line(input, group, rule);
        found.into_iter().map(|(line, _)| line).collect::<Vec<_>>()
    };
    // `to_string` with a second parameter is no replacement for `Display`.
    let input = b"struct A;\nimpl A { fn to_string(&self) -> String { String::new() } }
struct B;\nimpl B { fn to_string(&self, n: u8) -> String { n.to_string() } }";
    assert_eq!(lines(input, Group::Traits, "clippy::inherent_to_string"), [1]);
    // An assignment is no returned value. The function still needs `?` there.
    let input = b"fn a(v: Option<u8>) -> Option<u8> { Some(v?) }
fn b(v: Option<u8>) -> Option<u8> { return Some(v?); }
fn c(v: Option<u8>, w: &mut Option<u8>) -> Option<u8> { *w = Some(v?); None }
fn d(v: Option<u8>) -> Option<u8> { let _ = 1; Some(v?) }";
    assert_eq!(
        lines(input, Group::Options, "clippy::needless_question_mark"),
        [0, 1, 3]
    );
    // A `for` loop holds its iterator, so the body cannot call `next` on it.
    // A use after the loop needs `by_ref`. The edit without it moves the iterator.
    // The last line holds a loop in a method. A check of free functions only misses it.
    let input = b"fn a(v: Vec<u8>) { let mut it = v.into_iter(); while let Some(x) = it.next() { drop(x); } }
fn b(v: Vec<u8>) { let mut it = v.into_iter(); while let Some(x) = it.next() { drop((x, it.next())); } }
fn c(v: Vec<u8>) -> usize { let mut it = v.into_iter(); while let Some(x) = it.next() { if x > 1 { break; } } it.count() }
struct W { it: std::vec::IntoIter<u8> }
impl W { fn d(&mut self) { while let Some(x) = self.it.next() { drop(x); } } }";
    assert_eq!(lines(input, Group::Loops, "clippy::while_let_on_iterator"), [0, 2, 4]);
    assert_eq!(
        replacements(input, Group::Loops, "clippy::while_let_on_iterator"),
        ["for x in it", "for x in it.by_ref()", "for x in self.it.by_ref()"]
    );
    // Before Rust 2024 the value of a call can hold a borrow that the `let` keeps alive.
    let input = b"fn a(a: u8) -> u8 { let x = a + 1; x }
fn b(v: &[u8]) -> Option<&u8> { let x = v.first(); x }";
    assert_eq!(lines(input, Group::Statements, "clippy::let_and_return"), [0]);
    // Only an exported macro reaches another crate. `print!(..)` has the standard delimiter of Clippy.
    let input = b"#[macro_export]\nmacro_rules! a { () => { crate::A }; }
macro_rules! b { () => { crate::A }; }
struct A;\nimpl A { fn f(&self) { print!(\"a\"); } }";
    let group = Group::Modules {
        files: &[],
        limit: 16,
        braces: &[],
        ordering: &[],
    };
    assert_eq!(lines(input, group, "clippy::crate_in_macro_def"), [1]);
    assert!(lines(input, group, "clippy::nonstandard_macro_braces").is_empty());
}

/// Clippy gives no `must_use_candidate` finding when a parameter can change: a type parameter, `impl Trait`,
/// a trait object or a function pointer, and `self` of a struct with a field of a type parameter.
/// A finding there proposes `#[must_use]` on a function that can work through its argument.
#[test]
fn changing_parameters() {
    let input = b"pub struct G<T> { pub t: T }
pub struct P<T> { pub p: std::marker::PhantomData<T>, pub n: u8 }
pub fn a<T>(t: T) -> u8 { drop(t); 1 }
pub fn b<T>(t: &T) -> u8 { let _ = t; 1 }
pub fn c(t: impl Copy) -> u8 { let _ = t; 1 }
pub fn d(t: &dyn std::fmt::Debug) -> u8 { let _ = t; 1 }
pub fn e(t: fn() -> u8) -> u8 { t() }
pub fn f(t: Vec<u8>) -> usize { t.len() }
pub fn l(t: &str) -> usize { t.len() }
impl<T> G<T> { pub fn n(&self) -> u8 { 1 } pub fn o(self) -> u8 { 1 } pub fn p(t: T) -> Self { G { t } } }
impl<T> P<T> { pub fn q(&self) -> u8 { self.n } }
pub fn z<T: Copy>(t: [T; 2]) -> T { t[0] }
pub fn aa(_: fn() -> u8) -> u8 { 1 }";
    let function = "this function could have a `#[must_use]` attribute";
    let method = "this method could have a `#[must_use]` attribute";
    assert_eq!(
        by_line(input, Group::Signatures, "clippy::must_use_candidate"),
        [(7, function), (8, function), (10, method), (12, function)].map(|(line, message)| (line, message.to_owned()))
    );
}

/// Clippy checks the name of each item, field, variant and binding. A check of plain bindings misses the others.
/// A trait fixes the names in its implementation, so `m` and `p` of the implementation get no finding.
/// The default list of Clippy permits `i`, `x`, `n`, `w` and `z` here.
#[test]
fn short_item_names() {
    let input = b"pub fn f(x: u8, a: u8) -> u8 { let i = x; let b = a; let n = i + b; n }
pub fn g(v: &[u8]) -> usize { v.iter().filter(|u| **u > 1).count() }
pub struct S { pub w: u8, pub c: u8 }
pub fn h(mut d: u8, o: Option<u8>) -> u8 { d += 1; match o { Some(ref e) => *e + d, k @ None => k.unwrap_or(d) } }
pub enum E { A, B }
pub trait T { fn m(&self, p: u8) -> u8; }
impl T for S { fn m(&self, p: u8) -> u8 { p } }
impl S { pub fn q(&self, r: u8) -> u8 { let (s, t) = (r, self.c); s + t } }
pub const K: u8 = 1;
pub mod z { pub type Y = u8; }
pub fn l(v: &[u8]) -> u8 { let mut m = 0; for e in v { m += e; } m }";
    let tree = rsc_syntax::parse(input, Edition::E2021);
    assert_eq!(tree.diagnostics(), []);
    let group = Group::Spelling {
        minimum: 1,
        nesting: 0,
        module: None,
        allowed: &["i", "j", "x", "y", "z", "w", "n"],
    };
    let found: Vec<_> = check(tree.root(), group, |r| r == "clippy::min_ident_chars")
        .expect("valid names")
        .into_iter()
        .filter_map(|hit| input.get(hit.finding.range))
        .map(String::from_utf8_lossy)
        .collect();
    assert_eq!(
        found.join(" "),
        "f a b g v u S c h d o e k E A B T m p q r s t K Y l v m e"
    );
}

/// The future limit includes equality. Frame, variant and argument limits exclude equality.
/// Never reuse a frame size from an earlier revision.
#[test]
fn size_limits() {
    let tree = rsc_syntax::parse(include_bytes!("../fixtures/stock/groups/async/lib.rs"), Edition::E2021);
    let group = Group::Futures {
        sizes: &[("big", 2050)],
        limit: 2050,
        held: &[],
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

fn proposals(input: &str, group: Group<'_>, rule: &str) -> Vec<Option<String>> {
    proposals_in(input, group, rule, Edition::E2024)
}

fn proposals_in(input: &str, group: Group<'_>, rule: &str, edition: Edition) -> Vec<Option<String>> {
    let tree = rsc_syntax::parse(input.as_bytes(), edition);
    assert_eq!(tree.diagnostics(), []);
    check(tree.root(), group, |r| r == rule)
        .expect("resolved inputs")
        .into_iter()
        .map(|hit| {
            let mut edits = hit.finding.edits();
            if edits.is_empty() {
                return None;
            }
            // All parts use original offsets. At the same start, replace before inserting.
            edits.sort_by_key(|(range, _, _)| (range.start, range.end));
            let mut text = input.to_owned();
            for (range, _, value) in edits.into_iter().rev() {
                text.replace_range(range, &value);
            }
            Some(text)
        })
        .collect()
}

/// A function value counts as a use. Direct calls alone miss `second` and falsely flag `pair`.
/// Emit the diagnostics in first-use order, even when the declarations have the opposite order.
#[test]
fn single_use_order() {
    let input = "type first = u8; macro_rules! first {()=>{0}} \
                 fn r#first()->u8{1} pub(crate) fn second()->u8{2} fn pair()->u8{3} pub fn exposed()->u8{4} \
                 pub fn run()->u8{let call:fn()->u8=r#second;let _backup:fn()->u8=pair; \
                 let a:first=first!();a+first()+call()+pair()+exposed()}";
    let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
    assert_eq!(tree.diagnostics(), []);
    let hits = check(tree.root(), Group::Flow(&[]), |r| r == "clippy::single_call_fn").expect("resolved functions");
    let span = |text: &str| {
        let start = input.rfind(text).expect("expected declaration or reference");
        start..start + text.len()
    };
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].finding.range, span("pub(crate) fn second()->u8{2}"));
    assert_eq!(hits[0].locations, [span("r#second")]);
    assert_eq!(hits[1].finding.range, span("fn r#first()->u8{1}"));
    assert_eq!(hits[1].locations, [span("first")]);
}

/// A rename must reach the recursive argument. A name collision can redirect that argument to another binding.
#[test]
fn recursive_parameter_uses() {
    let rule = "clippy::only_used_in_recursion";
    let input = "fn go(v:i32)->i32{go(v+2)}";
    assert_eq!(
        proposals(input, Group::Flow(&[]), rule),
        [Some("fn go(_v:i32)->i32{go(_v+2)}".to_owned())]
    );
    assert_eq!(
        proposals("fn go(v:i32)->i32{let _v=4;go(v+2)}", Group::Flow(&[]), rule),
        [None]
    );
}

/// A closure return must stay in the closure. A conversion in a match arm cannot become a direct binding.
#[test]
fn control_flow_edits() {
    let input = "fn show(a:&[u8]){a.iter().for_each(|n|{if *n==0{return;} println!(\"{n}\");});}";
    assert_eq!(
        proposals(input, Group::Iterators(u32::MAX), "clippy::needless_for_each"),
        [None]
    );
    let binding = "clippy::manual_let_else";
    assert_eq!(
        proposals(
            "fn set(v:Option<u8>){let n=match v { Some(x) => x+1, None => return };}",
            Group::Branches,
            binding
        ),
        [None]
    );
    let input = "fn set(v:Option<u8>){let r#type=match v { Some(x) => x, None => return };}";
    assert_eq!(
        proposals(input, Group::Branches, binding),
        [Some(
            "fn set(v:Option<u8>){let Some(r#type) = v else { return };}".to_owned()
        )]
    );
}

/// A standalone conversion must retain its integer type. Only a divisor can take the nonzero wrapper.
#[test]
fn nonzero_divisors() {
    let input = "fn f(x:u64,n:NonZeroU32)->u64{let _=x%u64::from(n.get());u64::from(n.get())}";
    assert_eq!(
        proposals(input, Group::Arithmetic(u32::MAX), "clippy::non_zero_suggestions"),
        [Some(
            "fn f(x:u64,n:NonZeroU32)->u64{let _=x%std::num::NonZeroU64::from(n);u64::from(n.get())}".to_owned()
        )]
    );
}

/// Keep an index used by arithmetic. An option that the branch changes before the read has no known variant, so the
/// rule stays silent. Do not move work before a call. The edit of `needless_range_loop` keeps the body and names the
/// item with a placeholder, as the driver does.
#[test]
fn evaluation_order() {
    let input = "fn f(a:&[u8]){for i in 0..a.len(){see(a[i]+1);}}";
    assert_eq!(
        proposals(input, Group::Loops, "clippy::needless_range_loop"),
        [Some("fn f(a:&[u8]){for <item> in &a{see(a[i]+1);}}".to_owned())]
    );
    let input = "fn f(mut v:Option<u32>){if v.is_some(){v=Some(3);take(v.unwrap());}}";
    assert_eq!(proposals(input, Group::Options, "clippy::unnecessary_unwrap"), []);
    let input = "fn f(){if flag(){take(1);a();}else{take(1);b();}}";
    assert_eq!(
        proposals(input, Group::Branches, "clippy::branches_sharing_code"),
        [None]
    );
}

/// NaN has no ordering. Formatting the destination can also conflict with an exclusive borrow.
#[test]
fn comparison_and_format_inputs() {
    let input = "fn f(n:f32){if n<5.0 {a();} else if n>5.0 {b();} else {c();}}";
    assert_eq!(
        proposals(input, Group::Booleans(u32::MAX), "clippy::comparison_chain"),
        [None]
    );
    let input = r#"fn f(mut s:String){s.push_str(&format!("{}",s));}"#;
    assert_eq!(proposals(input, Group::Strings, "clippy::format_push_string"), [None]);
}

/// A later use can observe capacity. A push can read the same vector. One reservation cannot replace two.
#[test]
fn vector_initializers() {
    let push = "clippy::vec_init_then_push";
    for input in [
        "fn f(){let mut v=Vec::new();v.push(1);v.push(2);let _=r#v.capacity();}",
        "fn f(){let mut v=Vec::new();v.push(1);v.push(v.len());}",
        "fn f(){let mut v=Vec::new();v.push(1);/* keep */v.push(2);}",
    ] {
        assert_eq!(proposals(input, Group::Storage, push), [None]);
    }
    let reserve = "clippy::reserve_after_initialization";
    for input in [
        "fn f(){let mut v=Vec::<u16>::new();v.reserve(8);v.reserve(16);}",
        "fn f(){let mut v=Vec::<u16>::new();v.reserve(8);show!(r#v);}",
    ] {
        assert_eq!(proposals(input, Group::Storage, reserve), [None]);
    }
}

/// A raw use can expose the same string capacity or static type as an ordinary use.
#[test]
fn observed_storage() {
    let input = "fn name(mut a:String,b:&String)->usize{a=b.clone(); r#a.capacity()}";
    assert_eq!(proposals(input, Group::Borrows, "clippy::assigning_clones"), [None]);
    let input = "static DATA:once_cell::sync::Lazy<String>=once_cell::sync::Lazy::new(String::new);
        fn cache()->&'static once_cell::sync::Lazy<String>{&r#DATA}";
    assert_eq!(
        proposals(input, Group::Standard(u32::MAX), "clippy::non_std_lazy_statics"),
        [None]
    );
}

/// The strip binding must be fresh, so a function that uses the name `stripped` gets the placeholder of the driver. An
/// escaped prefix has a different byte count from its source spelling. The index 2 does not strip the one byte of `\n`.
#[test]
fn prefix_edits() {
    let rule = "clippy::manual_strip";
    let input = r#"fn keep(s:&str,stripped:&str){if s.starts_with("a"){let _=&s[1..];}}"#;
    let placeholder =
        r#"fn keep(s:&str,stripped:&str){if let Some(<stripped>) = s.strip_prefix("a") {let _=<stripped>;}}"#;
    assert_eq!(
        proposals(input, Group::Standard(u32::MAX), rule),
        [Some(placeholder.to_owned())]
    );
    let escaped = r#"fn keep(s:&str){if s.starts_with("\n"){let _=&s[2..];}}"#;
    assert_eq!(proposals(escaped, Group::Standard(u32::MAX), rule), []);
}

/// The stored integer must keep its value across a rounding carry. Another rounded decimal can change a fraction.
#[test]
fn rounded_float() {
    let input = "fn f(){let n:f32=33_554_435.0;let x:f32=0.1;}";
    assert_eq!(
        proposals(input, Group::Arithmetic(u32::MAX), "clippy::lossy_float_literal"),
        [Some("fn f(){let n:f32=33_554_436.0;let x:f32=0.1;}".to_owned()), None]
    );
}

/// Moving a condition under a new operator must preserve the entire operand and both branches.
#[test]
fn boolean_operands() {
    let check = |rule: &str, before: &str, after: &str| {
        let wrap = |body: &str| format!("fn f(a:bool,b:bool,c:bool){{{body}}}");
        assert_eq!(
            proposals(&wrap(before), Group::Booleans(u32::MAX), &format!("clippy::{rule}")),
            [Some(wrap(after))],
            "{rule}"
        );
    };
    check(
        "manual_assert",
        r#"if a && b { panic!("bad"); }"#,
        r#"assert!(!(a && b), "bad");"#,
    );
    check("manual_assert", r#"if !a { panic!("bad"); }"#, r#"assert!(a, "bad");"#);
    check(
        "manual_assert",
        r#"if a == b { panic!("bad"); }"#,
        r#"assert!(a != b, "bad");"#,
    );
    check(
        "collapsible_if",
        "if a || b { if b || c { return; } }",
        "if (a || b) && (b || c) { return; }",
    );
    check(
        "if_then_some_else_none",
        "let _=if !a { Some(3) } else { None };",
        "let _=(!a).then_some(3);",
    );
    check(
        "ifs_as_logical_ops",
        "let _=if a || b { c } else { false };",
        "let _=(a || b) && c;",
    );
    check(
        "ifs_as_logical_ops",
        "let _=if !a { c } else { false };",
        "let _=!a && c;",
    );
    check(
        "needless_bool",
        "let _=!if a || b { true } else { false };",
        "let _=!(a || b);",
    );
}

/// A method call dereferences its receiver, so the edit drops the `*` of the comparison. A `*` that stays before the
/// call would apply to the `bool` that the method returns.
#[test]
fn boolean_receivers() {
    let input = "fn f(s:&&str,v:&Option<u8>)->bool{*s == \"\" && *v == None}";
    for (rule, before, after) in [
        ("clippy::comparison_to_empty", "*s == \"\"", "s.is_empty()"),
        ("clippy::partialeq_to_none", "*v == None", "v.is_none()"),
    ] {
        assert_eq!(
            proposals(input, Group::Booleans(u32::MAX), rule),
            [Some(input.replace(before, after))]
        );
    }
}

/// A leading negation can apply to only one part of the condition. Swapping the branches would invert both parts.
#[test]
fn boolean_branch_order() {
    let rule = "clippy::if_not_else";
    let input = "fn f(a:bool,b:bool)->u8{if !a && b { 1 } else { 2 }}";
    assert!(proposals(input, Group::Booleans(u32::MAX), rule).is_empty());
    let input = "fn f(a:bool,b:bool)->u8{if a != b { 1 } else { 2 }}";
    assert_eq!(
        proposals(input, Group::Booleans(u32::MAX), rule),
        [Some(
            input.replace("a != b { 1 } else { 2 }", "a == b { 2 } else { 1 }")
        )]
    );
    assert!(proposals(&input.replace("bool", "Custom"), Group::Booleans(u32::MAX), rule).is_empty());
    let input = "fn f(a:bool,b:bool)->u8{if !(a && b) { 1 } else { 2 }}";
    assert_eq!(
        proposals(input, Group::Booleans(u32::MAX), rule),
        [Some("fn f(a:bool,b:bool)->u8{if (a && b) { 2 } else { 1 }}".to_owned())]
    );
}

/// A conditional binding cannot become a Boolean expression or a receiver.
#[test]
fn boolean_patterns() {
    for (rule, branches) in [
        ("clippy::needless_bool", "{true}else{false}"),
        ("clippy::bool_to_int_with_if", "{1}else{0}"),
        ("clippy::if_then_some_else_none", "{Some(2)}else{None}"),
        ("clippy::ifs_as_logical_ops", "{a}else{false}"),
        ("clippy::needless_bool_assign", "{a=true;}else{a=false;}"),
    ] {
        let input = format!("fn f(v:Option<u8>,mut a:bool){{let _=if let Some(_) = v {branches};}}");
        assert!(proposals(&input, Group::Booleans(u32::MAX), rule).is_empty(), "{rule}");
    }
}

/// A replacement must stay inside an outer operator. Rust requires a block after `else`.
#[test]
fn boolean_context() {
    for (rule, before, after) in [
        ("ifs_as_logical_ops", "!if a { b } else { false }", "!(a && b)"),
        (
            "needless_bool",
            "if c { false } else if a || b { true } else { false }",
            "if c { false } else { a || b }",
        ),
        (
            "bool_to_int_with_if",
            "if c { 2 } else if a { 1 } else { 0 }",
            "if c { 2 } else { i32::from(a) }",
        ),
    ] {
        let wrap = |s: &str| format!("fn f(a:bool,b:bool,c:bool){{let _={s};}}");
        assert_eq!(
            proposals(&wrap(before), Group::Booleans(u32::MAX), &format!("clippy::{rule}")),
            [Some(wrap(after))],
            "{rule}"
        );
    }
}

/// Only the final pair in a function, closure or async block can replace an early return with the condition.
/// Clippy keeps a sequence of guards and a guard with a comment. A finding there fails a build that denies warnings.
#[test]
fn boolean_return_guards() {
    let rule = "clippy::needless_bool";
    let input = "fn f(a:bool,b:bool)->bool{let g=|x:bool|{if x||b{return false;} true};if g(a){return true;}false}";
    assert_eq!(
        proposals(input, Group::Booleans(u32::MAX), rule),
        [
            Some(input.replace("if x||b{return false;} true", "!(x || b)")),
            Some(input.replace("if g(a){return true;}false", "g(a)")),
        ]
    );
    for input in [
        "fn f(v:Option<u8>,b:bool)->bool{if let Some(_)=v{return true;}if b{return true;}false}",
        "fn f(b:bool)->impl Future<Output=bool>{async move{if b{return true;}false}}",
    ] {
        assert_eq!(
            proposals(input, Group::Booleans(u32::MAX), rule),
            [Some(input.replace("if b{return true;}false", "b"))]
        );
    }
    // The formatter owns the line breaks of the condition.
    assert_eq!(
        proposals(
            "fn f(a:bool,b:bool)->bool{if a ||\n b{return true;}false}",
            Group::Booleans(u32::MAX),
            rule
        ),
        [Some("fn f(a:bool,b:bool)->bool{a ||\n b}".to_owned())]
    );
    for other in [
        "fn f(a:bool)->bool{!{if a{return true;}false}}",
        "fn f(a:bool)->bool{if a{return true;}true}",
        "fn f(a:bool)->bool{if a{return true;}let _=a;false}",
        "fn f(v:Option<bool>)->bool{if let Some(_)=v{return true;}false}",
        "fn f(a:bool,b:bool)->bool{if a{return false;}if b{return false;}true}",
        "fn f(a:bool)->bool{if a{return false;}/* why */true}",
    ] {
        assert!(proposals(other, Group::Booleans(u32::MAX), rule).is_empty(), "{other}");
    }
}

/// Before Rust 2024 a tail expression can keep a borrow alive beyond the local it borrows.
/// A parameter outlives that borrow. Withholding its edit loses a safe correction. A macro can declare the local.
#[test]
fn boolean_guard_temporary() {
    for (rule, ty, branches, value) in [
        ("clippy::needless_bool", "bool", "{return true;}false", "*n.borrow()"),
        ("clippy::needless_bool", "bool", "{true}else{false}", "*n.borrow()"),
        (
            "clippy::bool_to_int_with_if",
            "i32",
            "{1}else{0}",
            "i32::from(*n.borrow())",
        ),
        (
            "clippy::if_then_some_else_none",
            "Option<i32>",
            "{Some(1)}else{None}",
            "(*n.borrow()).then_some(1)",
        ),
    ] {
        let wrap = |expr: &str| format!("fn f()->{ty}{{let n=std::cell::RefCell::new(true);{expr}}}");
        let input = wrap(&format!("if *n.borrow(){branches}"));
        assert_eq!(
            proposals_in(&input, Group::Booleans(u32::MAX), rule, Edition::E2021),
            [None]
        );
        assert_eq!(proposals(&input, Group::Booleans(u32::MAX), rule), [Some(wrap(value))]);
    }
    let guard = |input| {
        proposals_in(
            input,
            Group::Booleans(u32::MAX),
            "clippy::needless_bool",
            Edition::E2021,
        )
    };
    assert_eq!(
        guard("fn f(n:std::cell::RefCell<bool>)->bool{if *n.borrow(){return false;}true}"),
        [Some("fn f(n:std::cell::RefCell<bool>)->bool{!*n.borrow()}".to_owned())]
    );
    assert_eq!(
        guard("fn f()->bool{local!(n);if *n.borrow(){return true;}false}"),
        [None]
    );
}

/// A call in the first branch must still run only when the full condition holds.
#[test]
fn boolean_method_branch() {
    let input = "fn f(a:bool,b:bool,s:&str)->bool{if a||b {s.is_empty()}else{false}}";
    assert_eq!(
        proposals(input, Group::Booleans(u32::MAX), "clippy::ifs_as_logical_ops"),
        [Some(
            "fn f(a:bool,b:bool,s:&str)->bool{(a || b) && s.is_empty()}".into()
        )]
    );
}

/// Logic errors precede the other checks in each function. A global sort would move the last error too early.
#[test]
fn boolean_item_order() {
    let input = b"pub fn first(a:bool,b:bool){let _=a==true;let _=a||(a&&b);let _=b||(b&&a);}
pub fn last(c:bool,d:bool){let _=d==true;let _=c||(c&&d);}";
    let tree = rsc_syntax::parse(input, Edition::E2024);
    let reports = check(tree.root(), Group::Booleans(u32::MAX), |_| true).expect("resolved bools");
    let spans: Vec<_> = reports.into_iter().map(|r| r.finding.range).collect();
    assert_eq!(spans, [48..57, 64..73, 34..41, 123..132, 109..116]);
}

/// A semicolon discards the branch value. Returning it instead can change the function's result type.
#[test]
fn boolean_discarded_values() {
    for (rule, branches) in [
        ("clippy::needless_bool", "{true;}else{false;}"),
        ("clippy::bool_to_int_with_if", "{1;}else{0;}"),
        ("clippy::ifs_as_logical_ops", "{b;}else{false;}"),
        ("clippy::collapsible_else_if", "{()}else{if b {2}else{3};}"),
    ] {
        let input = format!("fn f(a:bool,b:bool){{if a {branches}}}");
        assert!(proposals(&input, Group::Booleans(u32::MAX), rule).is_empty(), "{rule}");
    }
}

/// A binding still permits structural checks on the two blocks.
#[test]
fn boolean_pattern_branches() {
    let input = "fn f(v:Option<u8>,b:bool)->i32{if let Some(_)=v {1}else{if b {2}else{3}}}";
    assert_eq!(
        proposals(input, Group::Booleans(u32::MAX), "clippy::collapsible_else_if"),
        [Some(
            "fn f(v:Option<u8>,b:bool)->i32{if let Some(_)=v {1}else if b {2}else{3}}".to_owned()
        )]
    );
}

/// A call or a statement in the first block must run only when the condition holds. An eager call changes behavior.
/// A plain value needs no closure, even after a call in the condition. Clippy rejects its own closure there.
/// Clippy reports only the first `if` of a chain. A closure cannot contain `?`.
#[test]
fn boolean_lazy_values() {
    let rule = "clippy::if_then_some_else_none";
    for (before, after) in [
        ("if a { Some(g()) } else { None }", "a.then(|| g())"),
        ("if a { g(); Some(x.0) } else { None }", "a.then(|| { g(); x.0 })"),
        ("if a { Some(&x.0) } else { None }", "a.then_some(&x.0)"),
        (
            "if x.0.is_power_of_two() { Some(x) } else { None }",
            "x.0.is_power_of_two().then_some(x)",
        ),
    ] {
        let wrap = |s: &str| format!("fn f(a:bool,x:(u8,u8)){{let _={s};}}");
        assert_eq!(
            proposals(&wrap(before), Group::Booleans(u32::MAX), rule),
            [Some(wrap(after))]
        );
    }
    for other in [
        "fn f(a:bool,c:bool)->Option<u8>{if c { None } else if a { Some(1) } else { None }}",
        "fn f(a:bool)->Option<u8>{if a { Some(g()?) } else { None }}",
    ] {
        assert!(proposals(other, Group::Booleans(u32::MAX), rule).is_empty(), "{other}");
    }
}

/// Before Rust 2024 a condition cannot join a binding. Clippy keeps the nesting below a comment.
/// A finding there fails a build that denies warnings. An edit must not remove a comment after the inner `if`.
#[test]
fn boolean_nested_conditions() {
    let found = |input| {
        proposals_in(
            input,
            Group::Booleans(u32::MAX),
            "clippy::collapsible_if",
            Edition::E2021,
        )
    };
    for input in [
        "fn f(a:bool,v:Option<u8>){if a { if let Some(_)=v { return; } }}",
        "fn f(a:bool,b:bool){if a { /* why */ if b { return; } }}",
    ] {
        assert!(found(input).is_empty(), "{input}");
    }
    assert_eq!(
        found("fn f(a:bool,b:bool){if a { if b { return; } /* why */ }}"),
        [None]
    );
}

/// With let chains, the pinned `collapsible_if` joins an outer `if let` and an inner `if let` with `&&`.
/// Before, the native rule skipped an outer binding and gave no edit for an inner one (backtrace, ignore).
/// Below Rust 1.88 a let chain is not available, so the nesting stays.
#[test]
fn let_chain_edits() {
    let input = "fn f(a:Option<u8>,b:bool){if let Some(x)=a { if b || x > 1 { return; } }\n\
        if b { if let Some(_)=a { return; } }}";
    let found = |minor| proposals(input, Group::Booleans(minor), "clippy::collapsible_if");
    assert_eq!(
        found(88),
        [
            Some(
                "fn f(a:Option<u8>,b:bool){if let Some(x)=a && (b || x > 1) { return; }\n\
                if b { if let Some(_)=a { return; } }}"
                    .to_owned()
            ),
            Some(
                "fn f(a:Option<u8>,b:bool){if let Some(x)=a { if b || x > 1 { return; } }\n\
                if b && let Some(_)=a { return; }}"
                    .to_owned()
            ),
        ]
    );
    assert!(found(87).is_empty());
}

/// The pinned `write_with_newline` and `print_with_newline` report a format string that ends in its only line break.
/// The edit calls the `ln` form and removes the `\n`. A break that is the whole string goes with the comma before it.
/// A second break stays silent. The pinned `useless_format` converts a string without placeholders, and gives the
/// string itself to a borrow. Before, the native groups had no rule (corpus run 114: aho-corasick, num_enum_derive).
#[test]
fn newline_and_plain_formats() {
    let group = Group::Format {
        minor: u32::MAX,
        mixed: true,
        macros: &[],
    };
    let input = r#"fn f(w:W){write!(w, "\n");write!(w,"a\n");write!(w,"\x0a");write!(w,"a\r\n");print!("\n");eprint!("a\nb\n");}"#;
    let edit = |from: &str, to: &str| Some(input.replacen(from, to, 1));
    assert_eq!(
        proposals(input, group, "clippy::write_with_newline"),
        [
            edit(r#"write!(w, "\n")"#, "writeln!(w)"),
            edit(r#"write!(w,"a\n")"#, r#"writeln!(w,"a")"#),
            edit(r#"write!(w,"\x0a")"#, "writeln!(w)"),
        ]
    );
    assert_eq!(
        proposals(input, group, "clippy::print_with_newline"),
        [edit(r#"print!("\n")"#, "println!()")]
    );
    let plain = r#"fn g(){let _=format!("a{{}}");let _:&str=&format!("c");let _=format!("");let _=format!("d\n");}"#;
    let converted = |from: &str, to: &str| Some(plain.replacen(from, to, 1));
    assert_eq!(
        proposals(plain, group, "clippy::useless_format"),
        [
            converted(r#"format!("a{{}}")"#, r#""a{}".to_string()"#),
            converted(r#"&format!("c")"#, r#""c""#),
            converted(r#"format!("")"#, "String::new()"),
            converted(r#"format!("d\n")"#, r#""d\n".to_string()"#),
        ]
    );
}

/// The pinned `question_mark` reports a `match` of two arms whose other arm returns `None` or `Err(e)`. The edit is
/// `x?` when the arm gives its binding back, else a block that binds the value first. A closure without a stated
/// result type, an async fn and a `return` statement in a block keep the `match` (aho-corasick, ndarray, rust-ini).
#[test]
fn question_mark_matches() {
    let input = "fn a(x: Option<u8>) -> Option<u8> {
    let v = match x {
        Some(v) => v,
        None => return None,
    };
    Some(v)
}
fn b(x: Result<u8, E>) -> Result<u8, E> {
    match x {
        Ok(v) => {
            g(v);
        }
        Err(e) => return Err(e.into()),
    }
    Ok(1)
}
fn c(x: Option<u8>) -> Option<u8> {
    let f = || match x {
        Some(v) => v,
        None => return None,
    };
    let v = match x { Some(v) => v, None => { return None; } };
    Some(f() + v)
}
async fn d(x: Option<u8>) -> Option<u8> {
    let v = match x { Some(v) => v, None => return None };
    Some(v)
}
";
    let direct = "match x {\n        Some(v) => v,\n        None => return None,\n    }";
    let manual =
        "match x {\n        Ok(v) => {\n            g(v);\n        }\n        Err(e) => return Err(e.into()),\n    }";
    assert_eq!(
        proposals(input, Group::Options, "clippy::question_mark"),
        [
            Some(input.replacen(direct, "x?", 1)),
            Some(input.replacen(manual, "{\n        let v = x?;\n        g(v);\n    }", 1)),
        ]
    );
}

/// The pinned `unnecessary_map_or` reports `map_or(false, f)` from Rust 1.70, and `map_or(true, f)` on an `Option`
/// from Rust 1.82. The edit names the variant when the file shows it, also through `as_ref`. A comparison of the bare
/// closure parameter with a value becomes a comparison with `Some(value)`, which each Rust version accepts. A receiver
/// of another stated type has its own `map_or`. Before, `|x| *x == 3` withheld the edit (proc-macro-error-attr), and
/// `w.map_or` was reported.
#[test]
fn map_or_forms() {
    let input = "fn f(a: Option<u8>, r: Result<u8, E>, s: &str, w: W) {
    let _ = a.map_or(false, |x| x > 1);
    let _ = r.map_or(false, |x| x > 1);
    let _ = w.get_value().map_or(false, |x| x > 1);
    let _ = s.find('a').map_or(true, |i| i > 2);
    let _ = a.map_or(false, |x| x == 3);
    let _ = r.map_or(true, |x| x > 1);
    let _ = w.next().map_or(true, |x| x > 1);
    let _ = a.map_or(0, |x| x);
    let _ = w.map_or(false, |x| x > 1);
    let _ = a.as_ref().map_or(false, |x| *x == 3);
}
";
    let found = |minor| proposals(input, Group::Iterators(minor), "clippy::unnecessary_map_or");
    let edit = |from: &str, to: &str| Some(input.replacen(from, to, 1));
    let some = edit("a.map_or(false, |x| x > 1)", "a.is_some_and(|x| x > 1)");
    let ok = edit("r.map_or(false, |x| x > 1)", "r.is_ok_and(|x| x > 1)");
    let none = edit(
        "s.find('a').map_or(true, |i| i > 2)",
        "s.find('a').is_none_or(|i| i > 2)",
    );
    let adapted = edit(
        "a.as_ref().map_or(false, |x| *x == 3)",
        "a.as_ref().is_some_and(|x| *x == 3)",
    );
    let equal = edit("a.map_or(false, |x| x == 3)", "a == Some(3)");
    assert_eq!(
        found(u32::MAX),
        [some.clone(), ok.clone(), None, none, equal.clone(), adapted.clone()]
    );
    assert_eq!(found(81), [some, ok, None, equal.clone(), adapted]);
    assert_eq!(found(69), [equal]);
}

/// A restricted item such as `pub(crate)` is not exported. Clippy reports an item without its documentation.
/// A finding on a restricted item fails a build that denies warnings. A range with documentation selects other text.
#[test]
fn exported_items() {
    for (group, rule, item, reported) in [
        (
            Group::Definitions(u32::MAX),
            "exhaustive_enums",
            "enum E{A}",
            "pub enum E{A}",
        ),
        (
            Group::Definitions(u32::MAX),
            "exhaustive_structs",
            "struct S{pub a:u8}",
            "pub struct S{pub a:u8}",
        ),
        (
            Group::Members,
            "missing_inline_in_public_items",
            "fn f()->u8{1}",
            "pub fn f()->u8{1}",
        ),
        (Group::Signatures, "must_use_candidate", "fn f()->u8{1}", "f"),
        (
            Group::Signatures,
            "impl_trait_in_params",
            "fn f(x:impl Copy){}",
            "impl Copy",
        ),
        (
            Group::Signatures,
            "not_unsafe_ptr_arg_deref",
            "fn f(p:*const u8)->u8{unsafe{*p}}",
            "p",
        ),
        (
            Group::Docs(None),
            "missing_errors_doc",
            "fn f()->Result<u8,u8>{Ok(1)}",
            "pub fn f()->Result<u8,u8>",
        ),
    ] {
        let spans = |visibility: &str| {
            let input = format!("/// Text.\n{visibility} {item}");
            let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
            check(tree.root(), group, |r| r.strip_prefix("clippy::") == Some(rule))
                .expect("resolved input")
                .into_iter()
                .map(|r| input.get(r.finding.range).expect("item boundaries").to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(spans("pub"), [reported], "{rule}");
        assert!(spans("pub(crate)").is_empty(), "{rule}");
    }
    // A method of a type without `pub` is not exported. Clippy reads only the function for an `impl Trait` parameter.
    let method = |owner: &str, rule: &str| {
        let input = format!(
            "{owner} struct S;\nimpl S {{\npub fn f(&self) -> u8 {{ 1 }}\npub fn g(&self, x: impl Copy) {{}}\n}}"
        );
        reported(&input, Group::Signatures, rule)
    };
    assert_eq!(method("pub", "clippy::must_use_candidate"), [("f".to_owned(), true)]);
    assert!(method("pub(crate)", "clippy::must_use_candidate").is_empty());
    assert_eq!(
        method("pub(crate)", "clippy::impl_trait_in_params"),
        [("impl Copy".to_owned(), false)]
    );
}

/// Another attribute can stand beside `#[must_use]`. Removing the text up to the function also removes that attribute.
/// A function with documentation or another attribute is still a candidate. A trait fixes the arguments of its implementation.
#[test]
fn function_attributes() {
    assert_eq!(
        proposals(
            "#[must_use]\n#[inline]\npub fn f(){}",
            Group::Signatures,
            "clippy::must_use_unit"
        ),
        [Some("#[inline]\npub fn f(){}".to_owned())]
    );
    let input = "/// Text.\n#[inline]\npub fn f()->u8{1}";
    assert_eq!(
        proposals(input, Group::Signatures, "clippy::must_use_candidate"),
        [Some(input.replace("pub", "#[must_use]\npub"))]
    );
    let args = "a:u8,b:u8,c:u8,d:u8,e:u8,f:u8,g:u8,h:u8";
    let input = format!("struct S;impl T for S{{fn t({args}){{}}}}impl S{{fn s({args}){{}}}}");
    let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
    let found = check(tree.root(), Group::Signatures, |r| r == "clippy::too_many_arguments").expect("resolved input");
    let spans: Vec<_> = found.iter().map(|r| input.get(r.finding.range.clone())).collect();
    assert_eq!(spans, [Some(format!("fn s({args})").as_str())]);
}

fn documented(input: &str, rule: &str) -> Vec<(String, bool)> {
    reported(input, Group::Docs(None), rule)
}

fn reported(input: &str, group: Group<'_>, rule: &str) -> Vec<(String, bool)> {
    let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
    assert_eq!(tree.diagnostics(), []);
    check(tree.root(), group, |r| r == rule)
        .expect("resolved input")
        .into_iter()
        .map(|hit| {
            let range = hit.finding.range.clone();
            let text = if range.is_empty() {
                input.get(..range.end)
            } else {
                input.get(range)
            };
            (
                text.expect("line boundaries").to_owned(),
                !hit.finding.edits().is_empty(),
            )
        })
        .collect()
}

/// Clippy checks each documented word outside code, quotes and link targets. It accepts its default identifiers.
/// A finding on `OpenTelemetry`, a link target or a code span fails a build that denies warnings.
/// A link in brackets has its text without the brackets. Clippy omits the words of a table at the end of the text.
#[test]
fn documentation_words() {
    for (docs, words) in [
        (
            "/// Uses OpenTelemetry, Objective-C, CLI/Builder and '_' here.",
            &[][..],
        ),
        (
            "/// See <https://example.com/a_b> and [FooBar](https://example.com/a_b) here.",
            &[],
        ),
        ("/// See [FooBar] here.\n///\n/// [FooBar]: https://example.com", &[]),
        ("/// See [crate::FooBar] here.", &["crate::FooBar"]),
        (
            "/// Uses `a b foo_bar`, FooBar<T> and foo_bar(x) here.",
            &["FooBar", "foo_bar(x)"],
        ),
        (
            "/// > Uses foo_bar and https://example.com/x here.",
            &["https://example.com/x"],
        ),
        ("/// Uses foo_bar` here.", &["Uses foo_bar` here."]),
        ("/// | a | foo_bar |\n/// |---|---|\n/// | c | d |", &[]),
        (
            "/// | a | foo_bar |\n/// |---|---|\n/// | c | d |\n///\n/// After.",
            &["foo_bar"],
        ),
    ] {
        let found = documented(&format!("{docs}\npub fn f() {{}}"), "clippy::doc_markdown");
        assert_eq!(
            found.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>(),
            words,
            "{docs}"
        );
    }
    let field = documented(
        "pub struct S {\n    /// Holds FooBar here.\n    pub a: u8,\n}",
        "clippy::doc_markdown",
    );
    assert_eq!(field, [("FooBar".to_owned(), true)]);
}

/// Clippy reports each paragraph without a final mark, also the last one, on each documented item and field.
/// It accepts a list item, a paragraph before a list, and a link definition. A miss hides most findings of a project.
/// The mark belongs before the end of an emphasis, also one that opens on an earlier line. Clippy proposes no mark
/// after a parenthesis.
#[test]
fn documentation_paragraph_ends() {
    let rule = "clippy::doc_paragraphs_missing_punctuation";
    for (docs, ends) in [
        ("/// No end", &[("/// No end", true)][..]),
        ("//! No end", &[("//! No end", true)]),
        ("/// One.\n///\n/// Two", &[("/// One.\n///\n/// Two", true)]),
        ("/// Intro to a list\n///\n/// - item one\n/// - item two", &[]),
        (
            "/// See [text]\n///\n/// [text]: https://example.com",
            &[("/// See [text]", true)],
        ),
        ("/// Ends with *emphasis*", &[("/// Ends with *emphasis", true)]),
        (
            "/// Ends with `data_length`_",
            &[("/// Ends with `data_length`_", true)],
        ),
        ("/// Ends with (text)", &[("/// Ends with (text)", false)]),
        // A strong emphasis can open on an earlier line of the paragraph (hyper).
        ("/// Start **strong\n/// end.**", &[]),
        (
            "/// Start **strong\n/// end**",
            &[("/// Start **strong\n/// end", true)],
        ),
    ] {
        let found = documented(&format!("{docs}\npub fn f() {{}}"), rule);
        let found: Vec<_> = found.iter().map(|(text, edit)| (text.as_str(), *edit)).collect();
        assert_eq!(found, ends, "{docs}");
    }
}

/// Clippy checks the first paragraph of an exported free item only. A method keeps its long paragraph.
#[test]
fn documentation_first_paragraph() {
    let docs = "/// This paragraph describes how the caller supplies an input value and receives the result after the operation finishes.
/// It includes a second sentence to show the cost of keeping unrelated details in the same long opening paragraph.
/// The remaining text covers error handling for empty inputs and cases in which the caller has to stop.\n";
    let rule = "clippy::too_long_first_doc_paragraph";
    let (first, _) = docs.rsplit_once("/// The remaining").expect("three lines");
    assert_eq!(
        documented(&format!("{docs}pub fn f() {{}}"), rule),
        [(first.to_owned(), true)]
    );
    for other in [
        format!("{docs}fn f() {{}}"),
        format!("pub struct S;\nimpl S {{\n{docs}pub fn f(&self) {{}}\n}}"),
    ] {
        assert!(documented(&other, rule).is_empty(), "{other}");
    }
}

/// Clippy omits a test function and a hidden item. An alias such as `io::Result` already requires the use of its value.
/// A finding there fails a build that denies warnings.
#[test]
fn attributes_and_result_aliases() {
    let rule = "clippy::missing_docs_in_private_items";
    assert_eq!(reported("fn d() {}", Group::Members, rule), [("d".to_owned(), false)]);
    for other in ["#[test]\nfn e() {}", "#[doc(hidden)]\nfn f() {}"] {
        assert!(reported(other, Group::Members, rule).is_empty(), "{other}");
    }
    let rule = "clippy::must_use_candidate";
    assert_eq!(
        reported("pub fn h() -> Option<u8> { None }", Group::Signatures, rule),
        [("h".to_owned(), true)]
    );
    for other in [
        "pub fn a() -> std::io::Result<u8> { Ok(1) }",
        "pub fn b() -> std::fmt::Result { Ok(()) }",
    ] {
        assert!(reported(other, Group::Signatures, rule).is_empty(), "{other}");
    }
}

/// A getter that returns another field of the same type is a probable defect. A method call on a field is no getter.
/// A constructor with a final comma keeps the declared order. A finding on either form fails a build that denies warnings.
#[test]
fn getters_and_constructors() {
    let input = "pub struct A{a:u8,b:u8,d:Vec<u8>}\nimpl A{\npub fn a(&self)->&u8{&self.b}\npub fn d(&self)->usize{self.d.len()}\n}";
    assert_eq!(
        proposals(input, Group::Signatures, "clippy::misnamed_getters"),
        [Some(input.replace("&self.b", "&self.a"))]
    );
    let rule = "clippy::inconsistent_struct_constructor";
    let input = "pub struct S{x:u8,y:u8}\nfn f(x:u8,y:u8)->S{S {\n    y,\n    x,\n}}";
    assert_eq!(
        proposals(input, Group::Definitions(u32::MAX), rule),
        [Some(input.replace("y,\n    x", "x,\n    y"))]
    );
    let ordered = "pub struct S{x:u8,y:u8}\nfn f(x:u8,y:u8)->S{S { x, y, }}";
    assert!(proposals(ordered, Group::Definitions(u32::MAX), rule).is_empty());
}

/// Clippy accepts a safety comment above the block, above its statement or at its start. A method needs one too.
/// It keeps the comment at the block for a struct field. A missed block hides an unchecked claim.
#[test]
fn unsafe_block_comments() {
    let wrap = |body: &str| format!("unsafe fn f()->u8{{1}}\nstruct S{{x:u8}}\nimpl S{{fn m()->u8{{\n{body}\n}}}}");
    for (body, blocks) in [
        ("unsafe { f() }", &["unsafe { f() }"][..]),
        ("// SAFETY: text.\nunsafe { f() }", &[]),
        ("// SAFETY: text.\nu8::max(\n1,\nunsafe { f() },\n)", &[]),
        ("unsafe {\n// SAFETY: text.\nf()\n}", &[]),
        ("// SAFETY: text.\nS {\nx: unsafe { f() },\n}.x", &["unsafe { f() }"]),
        ("unsafe {\nf();\nf()\n}", &["unsafe {"]),
    ] {
        let found = reported(&wrap(body), Group::Platform, "clippy::undocumented_unsafe_blocks");
        let found: Vec<_> = found.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(found, blocks, "{body}");
    }
}

/// Clippy follows a block, each branch and each arm to the returned values. A function without a result returns none.
/// A finding on the whole `match` gives an edit that returns from no arm. A macro that panics gives no value.
#[test]
fn implicit_returns() {
    let rule = "clippy::implicit_return";
    let found = |body: &str, result: &str| {
        let input = format!("struct S;\nimpl S{{fn m(a:u8){result}{{{body}}}}}");
        let hits = reported(&input, Group::Statements, rule);
        hits.into_iter().map(|(text, _)| text).collect::<Vec<_>>()
    };
    assert_eq!(found("unsafe { g() }", "->u8"), ["g()"]);
    assert_eq!(
        found("match a { 0 => 1, 1 => { g() } _ => panic!() }", "->u8"),
        ["1", "g()"]
    );
    assert_eq!(
        found("if a > 1 { 1 } else if a > 0 { 2 } else { 3 }", "->u8"),
        ["1", "2", "3"]
    );
    assert_eq!(found("loop { if g() == 1 { break 2; } }", "->u8"), ["break 2"]);
    assert_eq!(found("vec![1]", "->Vec<u8>"), ["vec![1]"]);
    assert_eq!(
        found("match a { 0 | 1 => 2, _ => { #[allow(unused)] g() } }", "->u8"),
        ["2", "g()"]
    );
    assert_eq!(found("'a: loop { loop { break 'a 1; } }", "->u8"), ["break 'a 1"]);
    assert_eq!(found("fn inner()->u8{ 2 } inner()", "->u8"), ["inner()", "2"]);
    assert!(found("g()", "").is_empty());
    // Clippy reports a shared `ref` binding, also in a field pattern. It leaves `ref mut`.
    let input =
        "struct P{a:u8,z:u8}\nfn f(p:&mut P,o:&mut Option<u8>){let P{ref a,..}=*p;if let Some(ref mut b)=*o{*b=*a;}}";
    assert_eq!(
        reported(input, Group::Branches, "clippy::ref_patterns"),
        [("ref a".to_owned(), false)]
    );
}

/// Clippy reports each item, field and variant without documentation that the crate does not export.
/// A missed `pub(crate)` item or module hides most findings of a project. A receiver makes a function a method.
#[test]
fn undocumented_private_items() {
    let rule = "clippy::missing_docs_in_private_items";
    let input = "pub(crate) fn a() {}\nmod n;\nmod o {\n//! Text.\n}\nmod m { fn b() {} pub fn p() {} }\nenum E { V }\npub struct S { x: u8, pub y: u8 }\nimpl S { fn c(&mut self) {} fn d() {} pub fn e(&self) {} }\nconst K: u8 = 1;\n#[macro_export]\nmacro_rules! shared { () => {}; }";
    let tree = rsc_syntax::parse(input.as_bytes(), Edition::E2024);
    let found: Vec<_> = check(tree.root(), Group::Members, |r| r == rule)
        .expect("resolved input")
        .into_iter()
        .map(|hit| (input.get(hit.finding.range.clone()), hit.finding.message.to_string()))
        .collect();
    let expected = [
        ("a", "a function"),
        ("m", "a module"),
        ("b", "a function"),
        ("p", "a function"),
        ("E", "an enum"),
        ("V", "a variant"),
        ("x", "a field"),
        ("c", "a method"),
        ("d", "an associated function"),
        ("K", "a constant"),
    ]
    .map(|(name, what)| (Some(name), format!("missing documentation for {what}")));
    assert_eq!(found, expected);
}

/// Clippy counts each line with code in a function body, also a closing brace. A comment and a blank line do not count.
/// A function with 101 such lines is too long. One with 99 code lines and comments is not.
#[test]
fn function_line_count() {
    let rule = "clippy::too_many_lines";
    let block = "if a {\n}\n".repeat(50);
    let long = format!("fn f(a: bool) {{\nlet _ = a;\n{block}}}");
    assert_eq!(
        reported(&long, Group::Signatures, rule),
        [("fn f(a: bool)".to_owned(), false)]
    );
    let short = format!(
        "fn f(a: bool) {{\n// Text.\n\n/* Text. */\n{}}}",
        "let _ = a;\n".repeat(99)
    );
    assert!(reported(&short, Group::Signatures, rule).is_empty());
}

/// Clippy reports the value of a closure when that value has a type other than the unit type.
/// The syntax shows that type for a declared result type, a literal, a comparison, a reference, a cast, a tuple,
/// a struct value, `Some(..)` and a closure. A check of functions only misses each closure of a project.
/// A call of the unit type, a block without a value, a macro body and a range body give no finding.
#[test]
fn closure_returns() {
    let input = b"pub struct S { pub a: u8 }
pub fn g() -> u8 { 1 }
pub fn h() {}
pub fn c01() { let _ = |x: u8| x == 1; }
pub fn c02() { let _ = || 1; }
pub fn c03() { let _ = || \"a\"; }
pub fn c06() { let _ = |x: &'static S| &x.a; }
pub fn c08() { let _ = || h(); }
pub fn c09() { let _ = || { h(); }; }
pub fn c10() { let _ = || { h(); 1 }; }
pub fn c11() { let _ = |a: bool| if a { 1 } else { 2 }; }
pub fn c12() { let _ = |a: bool| if a { h() }; }
pub fn c13() { let _ = || -> u8 { g() }; }
pub fn c14() { let _ = || (1, 2); }
pub fn c16() { let _ = || S { a: 1 }; }
pub fn c17() { let _ = || Some(1); }
pub fn c18() { let _ = || format!(\"a\"); }
pub fn c20() { let _ = || println!(\"a\"); }
pub fn c22() { let _ = |x: u8| x as u16; }
pub fn c25() { let _ = || || 1; }
pub fn c26() { let _ = || 0..1; }
pub fn c33() { let _ = async { 1 }; }
pub fn c34() { let _ = |a: u8| match a { 0 => 1, _ => return 2 }; }
pub fn c35() { let _ = || { return 1; }; }
pub fn c38() { let _ = || (); }";
    let lines = [1, 3, 4, 5, 6, 9, 10, 10, 12, 13, 14, 15, 18, 19, 19, 21, 22];
    let message = "missing `return` statement";
    assert_eq!(
        by_line(input, Group::Statements, "clippy::implicit_return"),
        lines.map(|line| (line, message.to_owned()))
    );
    // A byte string keeps the braces of a struct value out of a format check.
    let texts = b"return 1
return x == 1
return 1
return \"a\"
return &x.a
return 1
return 1
return 2
return g()
return (1, 2)
return S { a: 1 }
return Some(1)
return x as u16
return || 1
return 1
return 1
return 1";
    let texts: Vec<_> = texts.split(|b| *b == b'\n').map(String::from_utf8_lossy).collect();
    assert_eq!(replacements(input, Group::Statements, "clippy::implicit_return"), texts);
}

// Each finding of the selected rules as the line of its start and its message, in line order.
fn by_line(input: &[u8], group: Group<'_>, prefix: &str) -> Vec<(usize, String)> {
    let tree = rsc_syntax::parse(input, Edition::E2021);
    assert_eq!(tree.diagnostics(), []);
    let mut rows: Vec<_> = check(tree.root(), group, |r| r.starts_with(prefix))
        .expect("resolved input")
        .into_iter()
        .map(|hit| {
            let line = input
                .iter()
                .take(hit.finding.range.start)
                .filter(|b| **b == b'\n')
                .count();
            (line, hit.finding.message.to_string())
        })
        .collect();
    rows.sort();
    rows
}

// The replacement texts of each finding of the selected rules, in source order. ` ; ` separates the parts of one edit.
fn replacements(input: &[u8], group: Group<'_>, prefix: &str) -> Vec<String> {
    let tree = rsc_syntax::parse(input, Edition::E2021);
    assert_eq!(tree.diagnostics(), []);
    let mut rows: Vec<_> = check(tree.root(), group, |r| r.starts_with(prefix))
        .expect("resolved input")
        .into_iter()
        .map(|hit| {
            let start = hit.finding.range.start;
            let texts: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, text)| text).collect();
            (start, texts.join(" ; "))
        })
        .collect();
    rows.sort();
    rows.into_iter().map(|(_, text)| text).collect()
}

/// Clippy proposes `v.map_or(default, |x| body)`. It adds `as_ref` or `as_mut` when the tested value is a reference.
/// An edit without `as_ref` moves the value out of a reference and does not compile.
/// A struct of the file shows the type of its field. The file does not show the type of a method result.
#[test]
fn option_edits() {
    let input = b"struct S { a: Option<u8>, b: u8, n: Option<String> }
fn g() -> u8 { 1 }
fn p00(o: Option<u8>) -> u8 { if let Some(x) = o { x } else { 5 } }
fn p01(o: Option<u8>) -> u8 { if let Some(x) = o { x } else { g() } }
fn p10(o: Option<u8>) -> u8 { if let Some(mut x) = o { x += 1; x } else { 5 } }
fn p11(o: &Option<String>) -> usize { if let Some(ref x) = *o { x.len() } else { 0 } }
fn p12(o: &Option<String>) -> usize { if let Some(x) = o { x.len() } else { 0 } }
fn p16(r: Result<u8, u8>) -> u8 { if let Ok(x) = r { x } else { g() } }
fn p18(o: Option<u8>) -> u8 { match o { None => 5, Some(x) => x + 1 } }
impl S { fn p33(&self) -> u8 { if let Some(x) = self.a { x } else { self.b } } }
impl S { fn p36(&mut self) -> usize { if let Some(x) = &mut self.n { x.push('a'); 1 } else { 0 } } }
fn p52(o: Option<u8>) -> u8 { if let Some(x) = o { x } else { let y = g(); y } }
fn p53(o: Option<u8>) -> u8 { if let Some(x) = o { x } else { { 5 } } }
fn p70(o: &mut Option<u8>) -> u8 { if let Some(x) = o { *x += 1; *x } else { 5 } }
fn h(v: Option<u8>) -> u8 { if let Some(x) = v { (x + 1) } else { (5) } }
fn r02(s: S) -> usize { if let Some(x) = s.n { x.len() } else { 0 } }
impl S { fn shared(&self, k: u8) -> u8 { match self.m.get(&k) { None => 0, Some(r) => self.sum(*r) } } }";
    let expected = [
        "o.map_or(5, |x| x)",
        "o.map_or_else(g, |x| x)",
        "o.map_or(5, |mut x| { x += 1; x })",
        "o.as_ref().map_or(0, |x| x.len())",
        "o.as_ref().map_or(0, |x| x.len())",
        "r.map_or_else(|_| g(), |x| x)",
        "o.map_or(5, |x| x + 1)",
        "self.a.map_or(self.b, |x| x)",
        "self.n.as_mut().map_or(0, |x| { x.push('a'); 1 })",
        "o.map_or_else(|| { let y = g(); y }, |x| x)",
        "o.map_or(5, |x| x)",
        "o.as_mut().map_or(5, |x| { *x += 1; *x })",
        "v.map_or((5), |x| x + 1)",
        "s.n.map_or(0, |x| x.len())",
        "",
    ];
    assert_eq!(
        replacements(input, Group::Options, "clippy::option_if_let_else"),
        expected
    );
}

/// Clippy reports `if let Some(x) = v { a } else { b }` and the same `match` when both values can move into closures.
/// A finding on an `else if` branch, a unit statement or a branch with `return` fails a build that denies warnings.
/// The message names `map_or_else` when the default value has a call or a statement.
/// The last line tests a method result and changes the receiver in a branch. The closure of Clippy's edit fails
/// the borrow check there (E0500), so the check gives no finding.
#[test]
fn option_branches() {
    let input = b"struct S{a:Option<u8>,b:u8}
fn g()->u8{1}
fn h(_:u8){}
fn a(o:Option<u8>)->u8{if let Some(x)=o{x}else{5}}
fn b(o:Option<u8>)->u8{if let Some(x)=o{x}else{g()}}
fn c(o:Option<u8>)->u8{match o{None=>5,Some(x)=>x+1}}
fn d(r:Result<u8,u8>)->u8{match r{Ok(x)=>x,Err(_)=>5}}
fn e(o:Option<u8>)->u8{if let Some(mut x)=o{x+=1;x}else{5}}
fn f(o:Option<u8>,s:&S)->u8{if let Some(x)=o{x+s.b}else{s.b}}
impl S{fn i(&self)->u8{if let Some(x)=self.a{x}else{self.b}}}
fn j(o:Option<u8>)->u8{if let Some(x)=o{x}else{let y=g();y}}
fn k(o:Option<u8>)->u8{let f=||if let Some(x)=o{x}else{5};f()}
fn l(o:Option<u8>)->u8{if let Some(x)=o{let f=|y:u8|->u8{return y+1;};f(x)}else{5}}
fn m(o:Option<u8>,c:bool)->u8{if c{1}else if let Some(x)=o{x}else{5}}
fn n(o:Option<(u8,u8)>)->u8{if let Some((a,b))=o{a+b}else{5}}
fn p(o:Option<u8>){if let Some(x)=o{h(x)}else{h(0)}}
fn q(o:Option<u8>)->u8{if let Some(x)=o{h(x)}else{h(0)};1}
fn r(o:Option<u8>)->Option<u8>{Some(if let Some(x)=o{x}else{return None})}
fn s(o:Option<u8>,r:Result<u8,()>)->Result<u8,()>{Ok(if let Some(x)=o{x}else{r?})}
fn t(o:Option<u8>)->u8{loop{let v=if let Some(x)=o{x}else{break 3};return v;}}
fn u(o:Option<u8>,mut v:Vec<u8>)->usize{if let Some(x)=o{v.push(x);v.len()}else{v.push(0);0}}
fn v(o:Option<u8>,s:&mut S)->u8{if let Some(x)=o{x+s.b}else{5}}
impl S{fn w(&mut self)->u8{if let Some(x)=self.a{x}else{self.b}}}
fn x(o:Option<S>)->u8{if let Some(s)=o{s.b}else{5}}
const fn y(o:Option<u8>)->u8{if let Some(x)=o{x}else{5}}
fn z(r:Result<u8,u8>)->u8{match r{Ok(x)=>x,Err(e)=>e}}
fn aa(o:Option<u8>)->u8{match o{Some(x) if x>1=>x,_=>5}}
impl S{fn ab(&mut self,k:u8)->u8{match self.m.get(&k){None=>0,Some(r)=>self.put(*r)}}}";
    let (eager, lazy) = (
        "use Option::map_or instead of an if let/else",
        "use Option::map_or_else instead of an if let/else",
    );
    let expected = [eager, lazy, eager, eager, eager, eager, eager, lazy, eager, eager];
    assert_eq!(
        by_line(input, Group::Options, "clippy::option_if_let_else"),
        (3..).zip(expected.map(str::to_owned)).collect::<Vec<_>>()
    );
}

/// Clippy compares a binding with the nearest earlier binding of its name in scope: in a block, a branch, an arm,
/// a loop or a closure. A check of the first statements of a body misses most findings of a project.
/// A binding of a completed block, of another branch or of another function is no earlier binding.
/// `for x in x` binds an item of the earlier value. That is a reuse. Clippy reports an unrelated binding there.
#[test]
fn shadowed_bindings() {
    let input = b"struct P{a:u8,b:u8}
fn g(x:u8)->u8{x}
fn a(x:u8)->u8{{let x=x+1;g(x)}}
fn b(x:Option<u8>)->u8{if let Some(x)=x{x}else{0}}
fn c(x:u8,o:Option<u8>)->u8{match o{Some(x)=>x,None=>x}}
fn d(x:Vec<u8>)->Vec<u8>{x.iter().map(|x|x+1).collect()}
fn e(x:u8,v:Vec<u8>)->Vec<u8>{v.iter().map(|x|x+1).collect()}
fn f(x:Vec<u8>)->u8{let mut n=0;for x in x{n+=x;}n}
fn h(x:u8)->u8{let mut x=x;x+=1;x}
fn i(x:u8)->u8{let x=&x;*x}
fn j(x:u8,o:Option<u8>)->u8{let x=o.map_or(0,|y|{let x=y;x});x}
fn k(x:u8)->u8{let x={let y=x;y};let y=1;x+y}
fn l(p:P)->u8{let a=1;let P{a,b}=p;a+b}
fn m(x:u8)->u8{{let y=x+1;g(y);}let y=2;x+y}
fn n(x:u8,o:Option<u8>)->u8{if let Some(y)=o{y}else{let y=x;y}}
fn o(x:u8)->u8{fn inner(x:u8)->u8{x}inner(x)}
fn q(x:u8)->u8{let y=x;let y=match y{0=>1,y=>y+1};y}
fn r(a:u8)->u8{let a=P{a,b:0}.a;a}
fn s(a:u8)->u8{let s=P{a:1,b:0};let a=s.a;a}
fn t(x:u8,v:Vec<u8>)->u8{let mut n=x;for x in v{n+=x;}n}";
    let (reuse, unrelated) = ("is shadowed", "shadows a previous, unrelated binding");
    let expected = [
        (2, format!("`x` {reuse}")),
        (3, format!("`x` {reuse}")),
        (4, format!("`x` {unrelated}")),
        (5, format!("`x` {reuse}")),
        (6, format!("`x` {unrelated}")),
        (7, format!("`x` {reuse}")),
        (8, "`mut x` is shadowed by itself in `x`".to_owned()),
        (9, "`x` is shadowed by itself in `&x`".to_owned()),
        (10, format!("`x` {unrelated}")),
        (10, format!("`x` {unrelated}")),
        (11, format!("`x` {reuse}")),
        (12, format!("`a` {unrelated}")),
        (16, format!("`y` {reuse}")),
        (16, "`y` is shadowed by itself in `y`".to_owned()),
        (17, format!("`a` {reuse}")),
        (18, format!("`a` {unrelated}")),
        (19, format!("`x` {unrelated}")),
    ];
    assert_eq!(by_line(input, Group::Statements, "clippy::shadow_"), expected);
}

/// Clippy reports a method with a body in an exported trait. It reports a method of a trait implementation
/// when the crate exports the trait and the type. A check of inherent methods misses both.
/// A private type, a private trait and `#[inline]` give no finding. Neither does an item of a private inline module.
/// rustc reads the outer name of the type only, so a reference, a slice and a tuple take the visibility of the trait.
/// Parentheses around a type are no tuple.
#[test]
fn exported_trait_methods() {
    let input = b"use std::fmt;
pub struct A;
struct B;
pub trait P { fn p(&self) -> u8 { 1 } fn q(&self); }
trait Q { fn r(&self) -> u8 { 1 } }
impl P for A { fn q(&self) {} }
impl P for B { fn q(&self) {} }
impl fmt::Display for A { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(\"a\") } }
impl fmt::Display for B { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(\"b\") } }
impl Default for A { fn default() -> Self { A } }
impl Clone for A { #[inline] fn clone(&self) -> Self { A } }
impl From<B> for A { fn from(_: B) -> Self { A } }
impl Q for A {}
mod inner { pub struct D; impl Default for D { fn default() -> Self { D } } pub trait S { fn t(&self) {} } }
impl P for &A { fn q(&self) {} }
impl P for [A] { fn q(&self) {} }
impl P for (A, B) { fn q(&self) {} }
pub struct C; impl P for (C) { fn q(&self) {} }
struct E; impl P for (E) { fn q(&self) {} }";
    let message = "missing `#[inline]` on a publicly callable function";
    assert_eq!(
        by_line(input, Group::Members, "clippy::missing_inline_in_public_items"),
        [3, 5, 7, 9, 11, 14, 15, 16, 17].map(|line| (line, message.to_owned()))
    );
}

/// Clippy keeps the result type of an exported function and of a method that a trait declares.
/// A finding there proposes a signature that other code cannot accept. A unit value has its own message.
/// Clippy reads each returned value: the last value of each branch and the value of each `return`.
/// A macro such as `bail!` can return an error. A finding on that function proposes a type that loses the error.
/// The range starts at the visibility or at `fn`. Documentation above the function is no part of it.
/// The edit keeps the type as the source writes it. Clippy prints `std::vec::Vec<u8>` for the last line.
#[test]
fn wrapped_results() {
    let input = b"pub struct A;
pub trait T { fn d(&self) -> Result<u8, ()> { Ok(1) } }
impl T for A { fn d(&self) -> Result<u8, ()> { Ok(2) } }
impl A { fn i(&self) -> Result<u8, ()> { Ok(1) } }
fn f() -> Result<u8, ()> { Ok(1) }
pub fn g() -> Result<u8, ()> { Ok(1) }
pub(crate) fn h() -> Result<u8, ()> { Ok(1) }
fn u() -> Result<(), ()> { Ok(()) }
impl A { pub fn e(&self) -> Result<u8, ()> { Ok(1) } }
fn o() -> Option<u8> { Some(1) }
fn m(a: bool) -> Result<u8, ()> { if a { Ok(1) } else { Ok(2) } }
fn r(a: bool) -> Result<u8, ()> { if a { return Ok(1); } Ok(2) }
struct B;
impl B { pub fn e(&self) -> Result<u8, ()> { Ok(1) } }
mod inner { pub fn f() -> Option<u8> { Some(1) } }
macro_rules! bail { () => { return Err(()) }; }
fn b(a: bool) -> Result<u8, ()> { if a { bail!(); } Ok(1) }
/// Text.
fn d() -> Option<u8> { Some(1) }
fn v() -> Option<Vec<u8>> { Some(Vec::new()) }";
    let result = "this function's return value is unnecessarily wrapped by `Result`";
    let option = "this function's return value is unnecessarily wrapped by `Option`";
    let expected = [
        (3, result),
        (4, result),
        (6, result),
        (7, "this function's return value is unnecessary"),
        (9, option),
        (10, result),
        (11, result),
        (13, result),
        (14, option),
        (18, option),
        (19, option),
    ];
    assert_eq!(
        by_line(input, Group::Options, "clippy::unnecessary_wraps"),
        expected.map(|(line, message)| (line, message.to_owned()))
    );
    assert_eq!(
        replacements(input, Group::Options, "clippy::unnecessary_wraps"),
        [
            "u8 ; 1",
            "u8 ; 1",
            "u8 ; 1",
            "() ; ",
            "u8 ; 1",
            "u8 ; 1 ; 2",
            "u8 ; 1 ; 2",
            "u8 ; 1",
            "u8 ; 1",
            "u8 ; 1",
            "Vec<u8> ; Vec::new()"
        ]
    );
}
