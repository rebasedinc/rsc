//! The upstream suite supplies independent bytes for both default formatting profiles.

use rsc_syntax::{Edition, parse};
use std::{
    env, fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "support/comparison.rs"]
mod comparison;
#[path = "../../../fuzz/format_tree.rs"]
mod format_tree;
#[path = "../../../fuzz/macro_tokens.rs"]
mod macro_tokens;
#[path = "support/pinned.rs"]
mod pinned;

/// Only an empty list or clause can disappear. Removing a predicate or a type argument changes the signature.
#[test]
fn empty_parameters_leave_all_bounds_and_arguments_visible() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let plain = tree(b"impl Trait for S {}");
    assert!(format_tree::equivalent(
        &plain,
        &tree(b"impl<> Trait<> for S<> where {}")
    ));
    for src in [
        b"impl<T> Trait for S {}".as_slice(),
        b"impl Trait<u8> for S {}",
        b"impl Trait for S where S: Bound {}",
    ] {
        let changed = tree(src);
        assert!(changed.diagnostics().is_empty());
        assert!(!format_tree::equivalent(&plain, &changed));
    }
    let call = tree(b"fn f(){g();}");
    assert!(format_tree::equivalent(&call, &tree(b"fn f(){g::<>();}")));
    assert!(!format_tree::equivalent(&call, &tree(b"fn f(){g::<T>();}")));
    assert!(!macro_tokens::preserved(
        &tree(b"m!(S<>);"),
        &tree(b"m!(S);"),
        Edition::E2021
    ));
}

/// Only an empty trait binder in a where clause can vanish. A broader comparison could hide a lost lifetime or capture.
#[test]
fn empty_trait_binders_do_not_hide_other_bounds() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let plain = tree(b"fn f<F>() where F: Send + Fn() {}");
    assert!(format_tree::equivalent(
        &plain,
        &tree(b"fn f<F>() where F: Send + for<> Fn() {}")
    ));
    for src in [
        b"fn f<F>() where F: Send + for<'a> Fn() {}".as_slice(),
        b"fn f<F>() where F: for<> Fn() {}",
        b"fn f<F>() where for<> F: Send + Fn() {}",
    ] {
        let changed = tree(src);
        assert!(changed.diagnostics().is_empty());
        assert!(!format_tree::equivalent(&plain, &changed));
    }
    assert!(!format_tree::equivalent(
        &tree(b"fn f() -> impl Sized + use<> {}"),
        &tree(b"fn f() -> impl Sized {}"),
    ));
    assert!(!macro_tokens::preserved(
        &tree(b"#[observe] fn f<F>() where F: Send + for<> Fn() {}"),
        &tree(b"#[observe] fn f<F>() where F: Send + Fn() {}"),
        Edition::E2021,
    ));
}

/// A joined numeric token represents two tuple fields only in a field-access suffix.
#[test]
fn tuple_field_comparison_distinguishes_indices_and_floats() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let joined = tree(b"fn f(){x.1.2;}");
    assert!(format_tree::equivalent(&joined, &tree(b"fn f(){x.1 .2;}")));
    assert!(!format_tree::equivalent(&joined, &tree(b"fn f(){x.2 .1;}")));
    assert!(!format_tree::equivalent(
        &tree(b"fn f(){1 .2;}"),
        &tree(b"fn f(){1.2;}")
    ));
}

/// Only a single tail expression can lose its block in an untyped closure.
#[test]
fn closure_comparison_keeps_statements_and_required_braces() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let flat = tree(b"fn f(){call(|| value());}");
    assert!(format_tree::equivalent(&flat, &tree(b"fn f(){call(|| { value() });}")));
    assert!(!format_tree::equivalent(
        &flat,
        &tree(b"fn f(){call(|| { value(); });}")
    ));
    assert!(!format_tree::equivalent(
        &flat,
        &tree(b"fn f(){call(|| { run(); value() });}")
    ));
    assert!(!format_tree::equivalent(
        &flat,
        &tree(b"fn f(){call(|| -> i32 { value() });}")
    ));
    let branch = tree(b"fn f(){call(|v| match v { _ => 1 });}");
    assert!(format_tree::equivalent(
        &branch,
        &tree(b"fn f(){call(|v| {match v { _ => 1 }});}")
    ));
    for changed in [
        b"fn f(){call(|v| {match v { _ => 2 }});}".as_slice(),
        b"fn f(){call(|v| {match v { _ => 1 };});}",
        b"fn f(){call(|v| {run(); match v { _ => 1 }});}",
    ] {
        assert!(!format_tree::equivalent(&branch, &tree(changed)));
    }
}

/// An untyped closure can add braces around one loop. The comparison must keep the loop and its control flow.
#[test]
fn loop_closure_comparison_keeps_the_condition_and_body() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let body = tree(b"fn f(){call(|| while ready { tick(); });}");
    assert!(format_tree::equivalent(
        &body,
        &tree(b"fn f(){call(|| { while ready { tick(); } });}")
    ));
    for changed in [
        b"fn f(){call(|| { while pending { tick(); } });}".as_slice(),
        b"fn f(){call(|| { while ready { break; } });}",
        b"fn f(){call(|| { stop(); while ready { tick(); } });}",
        b"fn f(){call(|| { while ready { tick(); }; });}",
        b"fn f(){call(|| -> () { while ready { tick(); } });}",
    ] {
        assert!(!format_tree::equivalent(&body, &tree(changed)));
    }
    let value = tree(b"fn f(){call(|| loop { break 3; });}");
    assert!(format_tree::equivalent(
        &value,
        &tree(b"fn f(){call(|| { loop { break 3; } });}")
    ));
    assert!(!format_tree::equivalent(
        &value,
        &tree(b"fn f(){call(|| { loop { break 4; } });}")
    ));
}

/// A redundant closure block cannot hide a changed endpoint, branch, statement, or unsafe context.
#[test]
fn closure_comparison_checks_nested_tail_values() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let range = tree(b"fn f(){apply(|x| x..=end);}");
    assert!(format_tree::equivalent(
        &range,
        &tree(b"fn f(){apply(|x| {{x..=end}});}")
    ));
    for changed in [
        b"fn f(){apply(|x| {{x..end}});}".as_slice(),
        b"fn f(){apply(|x| {{x..=other}});}",
        b"fn f(){apply(|x| {{x..=end;}});}",
        b"fn f(){apply(|x| {run(); {x..=end}});}",
    ] {
        assert!(!format_tree::equivalent(&range, &tree(changed)));
    }
    let branch = tree(b"fn f(){apply(|x| if x { a } else { b });}");
    assert!(!format_tree::equivalent(
        &branch,
        &tree(b"fn f(){apply(|x| {if x { b } else { a }});}")
    ));
    let call = tree(b"fn f(){apply(|x| unsafe { run(x) });}");
    assert!(format_tree::equivalent(
        &call,
        &tree(b"fn f(){apply(|x| {unsafe { run(x) }});}")
    ));
    assert!(!format_tree::equivalent(
        &call,
        &tree(b"fn f(){apply(|x| {{run(x)}});}")
    ));
}

/// Only the first pipe of a match arm is optional. Dropping an alternative or its guard changes which arm runs.
#[test]
fn match_arm_comparison_keeps_alternatives_and_guards() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let arm = tree(b"fn f(){match n{| 1 | 2 if ok=>a(),_=>b()}}");
    assert!(format_tree::equivalent(
        &arm,
        &tree(b"fn f(){match n{1 | 2 if ok=>a(),_=>b()}}")
    ));
    for changed in [
        b"fn f(){match n{2 if ok=>a(),_=>b()}}".as_slice(),
        b"fn f(){match n{1 | 2=>a(),_=>b()}}",
    ] {
        assert!(!format_tree::equivalent(&arm, &tree(changed)));
    }
    assert!(!macro_tokens::preserved(
        &tree(b"#[observe] fn f(){match n{| 1=>a(),_=>b()}}"),
        &tree(b"#[observe] fn f(){match n{1=>a(),_=>b()}}"),
        Edition::E2021,
    ));
}

/// Removing a match-arm block must keep its value and leave each pattern with its original body.
#[test]
fn match_arm_comparison_keeps_values_and_order() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let flat = tree(b"fn f(){match n{0=>a(),_=>b(),}}");
    assert!(format_tree::equivalent(
        &flat,
        &tree(b"fn f(){match n{0=>{a()} _=>{b()}}}")
    ));
    assert!(!format_tree::equivalent(
        &flat,
        &tree(b"fn f(){match n{0=>{a();} _=>{b()}}}")
    ));
    assert!(!format_tree::equivalent(
        &flat,
        &tree(b"fn f(){match n{0=>{b()} _=>{a()}}}")
    ));
}

/// A block can surround a macro value. A semicolon discards the value and a changed input can select another rule.
#[test]
fn arm_blocks_keep_the_macro_value_and_input() {
    let edition = Edition::E2024;
    let tree = |s: &'static [u8]| parse(s, edition);
    let flat = tree(b"fn f(){match n{0=>read!(x),_=>m::read!(3),}}");
    let blocks = tree(b"fn f(){match n{0=>{read!(x)} _=>{m::read!(3)}}}");
    assert!(format_tree::equivalent(&flat, &blocks));
    assert!(macro_tokens::preserved(&flat, &blocks, edition));
    for changed in [
        b"fn f(){match n{0=>{read!(x);} _=>{m::read!(3)}}}".as_slice(),
        b"fn f(){match n{0=>{g();read!(x)} _=>{m::read!(3)}}}",
        b"fn f(){match n{0=>{other!(x)} _=>{m::read!(3)}}}",
    ] {
        let changed = tree(changed);
        assert!(changed.diagnostics().is_empty());
        assert!(!format_tree::equivalent(&flat, &changed));
    }
    for changed in [
        b"fn f(){match n{0=>{read!(y)} _=>{m::read!(3)}}}".as_slice(),
        b"fn f(){match n{0=>{read![x]} _=>{m::read!(3)}}}",
        b"fn f(){match n{0=>{read!(x,)} _=>{m::read!(3)}}}",
    ] {
        let changed = tree(changed);
        assert!(changed.diagnostics().is_empty());
        assert!(!macro_tokens::preserved(&flat, &changed, edition));
    }
}

/// Braces and a terminator around a lone jump must preserve the target and the returned value.
/// Ignoring the entire jump can hide a different destination or an extra statement.
#[test]
fn arm_comparison_keeps_jump_operands() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let flat = tree(b"fn f(){loop{match n{0=>return x,_=>break}}}");
    assert!(format_tree::equivalent(
        &flat,
        &tree(b"fn f(){loop{match n{0=>{return x;} _=>{break}}}}")
    ));
    for changed in [
        b"fn f(){loop{match n{0=>{return y;} _=>{break}}}}".as_slice(),
        b"fn f(){loop{match n{0=>{return x;} _=>{continue}}}}",
        b"fn f(){loop{match n{0=>{a();return x;} _=>{break}}}}",
    ] {
        let changed = tree(changed);
        assert!(changed.diagnostics().is_empty());
        assert!(!format_tree::equivalent(&flat, &changed));
    }
}

/// A nested match or conditional can be the sole value of an arm block.
/// Dropping its statements or its final semicolon can change the value of the outer match.
#[test]
fn arm_blocks_keep_nested_control_flow() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let flat = tree(b"fn f(){match n{0=>match x{_=>a()},_=>if y{b()}else{c()}}}");
    assert!(format_tree::equivalent(
        &flat,
        &tree(b"fn f(){match n{0=>{match x{_=>a()}} _=>{if y{b()}else{c()}}}}")
    ));
    for changed in [
        b"fn f(){match n{0=>{match x{_=>b()}} _=>if y{b()}else{c()}}}".as_slice(),
        b"fn f(){match n{0=>{run();match x{_=>a()}} _=>if y{b()}else{c()}}}",
        b"fn f(){match n{0=>match x{_=>a()},_=>{if y{b()}else{c()};}}}",
    ] {
        let changed = tree(changed);
        assert!(changed.diagnostics().is_empty());
        assert!(!format_tree::equivalent(&flat, &changed));
    }
}

/// A Rust 2015 import or visibility can omit the root. Later editions and ordinary expressions need that distinction.
#[test]
fn path_roots_depend_on_the_edition_and_role() {
    for (absolute, plain) in [
        (b"use ::api::{A, B};".as_slice(), b"use api::{A, B};".as_slice()),
        (b"pub(in ::outer::inner) fn f() {}", b"pub(in outer::inner) fn f() {}"),
    ] {
        for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
            let before = parse(absolute, edition);
            let after = parse(plain, edition);
            assert_eq!(format_tree::equivalent(&before, &after), edition == Edition::E2015);
        }
    }
    let tree = |s: &'static [u8]| parse(s, Edition::E2015);
    for (before, after) in [
        (b"fn f(){::api::g()}".as_slice(), b"fn f(){api::g()}".as_slice()),
        (b"use ::api::A as B;", b"use api::A as C;"),
        (b"pub(in ::outer::inner) fn f() {}", b"pub(in outer) fn f() {}"),
    ] {
        assert!(!format_tree::equivalent(&tree(before), &tree(after)));
    }
}

/// Moving an alias or a macro import can change resolution even if all crate names survive.
#[test]
fn crate_order_preserves_bindings_and_scope() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2015);
    let original = tree(b"extern crate std as z; extern crate core; #[macro_use] extern crate m;");
    assert!(format_tree::equivalent(
        &original,
        &tree(b"extern crate core; extern crate std as z; #[macro_use] extern crate m;")
    ));
    for changed in [
        b"extern crate core as z; extern crate std; #[macro_use] extern crate m;".as_slice(),
        b"extern crate core; #[macro_use] extern crate m; extern crate std as z;",
        b"extern crate core; extern crate core; extern crate std as z; #[macro_use] extern crate m;",
    ] {
        assert!(!format_tree::equivalent(&original, &tree(changed)));
    }
    assert!(!format_tree::equivalent(
        &tree(b"mod z; mod a;"),
        &tree(b"mod a; mod z;")
    ));
}

/// Reordering conditional imports must keep each attribute and its macro punctuation on the same binding.
#[test]
fn imports_keep_the_condition_and_macro_input_on_each_binding() {
    let edition = Edition::E2021;
    let before = parse(b"#[doc = m!(a+-b)] use first; #[doc = m!(a+ -b)] use second;", edition);
    let ordered = parse(b"#[doc = m!(a+ -b)] use second; #[doc = m!(a+-b)] use first;", edition);
    let rebound = parse(b"#[doc = m!(a+ -b)] use first; #[doc = m!(a+-b)] use second;", edition);
    let lost = parse(b"#[doc = m!(a+ -b)] use second; #[doc = m!(a+ -b)] use first;", edition);
    assert!(format_tree::equivalent(&before, &ordered));
    assert!(macro_tokens::preserved(&before, &ordered, edition));
    assert!(!format_tree::equivalent(&before, &rebound));
    assert!(!macro_tokens::preserved(&before, &lost, edition));
}

/// A style or grammar change must match the pinned bytes and leave its answer stable on a second pass.
#[test]
fn pinned_default_styles() -> io::Result<()> {
    let suite = pinned::Suite::load(&Path::new(pinned::ROOT).join("cases.tsv"))?;
    assert_eq!(
        suite.check()?,
        pinned::Totals {
            exact: 786,
            compiler: 67,
            comments: 6
        }
    );
    Ok(())
}

/// The approved target for issue 5730 uses the source. Checking only that target hides a changed reference.
#[test]
fn replay_rejects_a_changed_original_behind_a_correction() -> Result<(), Box<dyn std::error::Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = env::temp_dir().join(format!("rsc-fmt-replay-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = changed_original(&dir);
    fs::remove_dir_all(&dir)?;
    let error = result.err().expect("replay accepted a changed original reference");
    assert_eq!(
        error.to_string(),
        "source/issue_5730.rs (2015, 2021): expected/issue_5730.rs differs at byte 0"
    );
    Ok(())
}

fn changed_original(dir: &Path) -> io::Result<pinned::Suite> {
    let suite = pinned::Suite::load(&Path::new(pinned::ROOT).join("cases.tsv"))?;
    suite.save(dir)?;
    let reference = dir.join("expected/issue_5730.rs");
    let mut bytes = fs::read(&reference)?;
    bytes[0] = b'M';
    fs::write(reference, bytes)?;
    pinned::Suite::load(&dir.join("cases.tsv"))
}
