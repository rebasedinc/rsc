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

/// An empty binder can vanish in front of a type or a bound. A broader comparison could hide a lost lifetime, a lost
/// capture or the binder of a closure, which rustc needs there.
#[test]
fn empty_binders_do_not_hide_other_bounds() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let plain = tree(b"fn f<F>() where F: Send + Fn() {}");
    for src in [
        b"fn f<F>() where F: Send + for<> Fn() {}".as_slice(),
        b"fn f<F>() where for<> F: Send + Fn() {}",
    ] {
        assert!(format_tree::equivalent(&plain, &tree(src)));
    }
    assert!(!format_tree::equivalent(
        &tree(b"fn f() { for<> || -> u8 { 1 }; }"),
        &tree(b"fn f() { || -> u8 { 1 }; }"),
    ));
    for src in [
        b"fn f<F>() where F: Send + for<'a> Fn() {}".as_slice(),
        b"fn f<F>() where F: for<> Fn() {}",
        b"fn f<F>() where for<'a> F: Send + Fn() {}",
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

/// `::` in front of the arguments of a type is a spelling. In an expression it selects another tree.
#[test]
fn type_arguments_can_lose_their_separator() {
    let tree = |s: &'static [u8]| parse(s, Edition::E2021);
    let plain = tree(b"type A = a::B<u8>; fn f<T: C<u8>>() -> D<u8> { B::<u8>::new() }");
    assert!(format_tree::equivalent(
        &plain,
        &tree(b"type A = a::B::<u8>; fn f<T: C::<u8>>() -> D::<u8> { B::<u8>::new() }")
    ));
    for src in [
        b"type A = a::B<u16>; fn f<T: C<u8>>() -> D<u8> { B::<u8>::new() }".as_slice(),
        b"type A = a::B; fn f<T: C<u8>>() -> D<u8> { B::<u8>::new() }",
        b"type A = a::B<u8>; fn f<T: C<u8>>() -> D<u8> { B<u8>::new() }",
    ] {
        assert!(!format_tree::equivalent(&plain, &tree(src)));
    }
    assert!(!macro_tokens::preserved(
        &tree(b"m!(B::<u8>);"),
        &tree(b"m!(B<u8>);"),
        Edition::E2021
    ));
}

/// The compiler reads the body of a rule as Rust. A changed matcher, name, repetition or empty statement changes what
/// the macro accepts, what it produces, or which lint its caller expects.
#[test]
fn definition_comparison_reads_each_body_as_rust() {
    let same = |a: &str, b: &str| {
        let [a, b] = [a, b].map(|s| parse(s.as_bytes(), Edition::E2021));
        assert!(
            [&a, &b]
                .iter()
                .all(|t| t.diagnostics().iter().all(|d| !d.rejects_parse()))
        );
        macro_tokens::preserved(&a, &b, Edition::E2021)
    };
    let rule = |matcher: &str, body: &str| format!("macro_rules! m {{ ({matcher}) => {{ {body} }} }}");
    for (matcher, old, new) in [
        ("$a:expr", "f($a,);", "f($a);"),
        ("$a:expr", "match 0 { _ => { $a } }", "match 0 { _ => $a, }"),
        ("$a:expr", "use b::$a; use a::c;", "use a::c; use b::$a;"),
        ("$a:expr", "vec![1, $a]", "vec![1, $a,]"),
        ("$($a:expr),*", "f($($a),*)", "f( $($a),* )"),
    ] {
        assert!(same(&rule(matcher, old), &rule(matcher, new)), "{old}");
    }
    for (matcher, old, new) in [
        ("$a:stmt", "match 0 { _ => { $a } }", "match 0 { _ => $a, }"),
        ("$a:expr", "f($a, $b);", "f($b, $a);"),
        ("$a:expr", "f(a); ;", "f(a);"),
        ("$a:expr", "other![1, $a]", "other![1, $a,]"),
        ("$a:expr", "other!(1 +-$a)", "other!(1 + -$a)"),
        ("$($a:expr),*", "f($($a),*)", "f($($a),*,)"),
    ] {
        assert!(!same(&rule(matcher, old), &rule(matcher, new)), "{old}");
    }
    assert!(!same(&rule("$a:expr", "$a"), &rule("$a:expr,", "$a")));
    assert!(!same(&rule("$a:expr", "$a"), &rule("$b:expr", "$a")));
    let two = "macro_rules! m { () => { 1 }; (a) => { 2 } }";
    assert!(same(two, "macro_rules! m { () => { 1 }; (a) => { 2 }; }"));
    assert!(!same(two, "macro_rules! m { (a) => { 2 }; () => { 1 } }"));
    let macro_2 = "macro m($a:expr) { f($a) }";
    assert!(same(macro_2, "macro m($a:expr) { f($a,) }"));
    assert!(!same(macro_2, "macro m($a:expr,) { f($a) }"));
    let read = "#[observe] macro_rules! m { () => { f(1) } }";
    assert!(!same(read, "#[observe] macro_rules! m { () => { f(1,) } }"));
}

/// Another macro with the name `cfg_select` can match the braces and commas of its branches. The compiler reads only
/// the code in them.
#[test]
fn branch_comparison_keeps_braces_and_commas() {
    let same = |a: &str, b: &str| {
        let [a, b] = [a, b].map(|s| parse(s.as_bytes(), Edition::E2024));
        assert!(a.diagnostics().is_empty() && b.diagnostics().is_empty());
        macro_tokens::preserved(&a, &b, Edition::E2024)
    };
    let select = |body: &str| format!("fn f() {{ cfg_select! {{ {body} }} }}");
    for (old, new) in [
        ("unix => { use b; use a; } _ => {}", "unix => { use a; use b; } _ => {}"),
        (
            "all(unix, x = \"y\",) => f(1,), _ => 2",
            "all(unix, x = \"y\") => f(1), _ => 2",
        ),
        (
            "a = \"b\" => { f(1,) } _ => g::<A, B>()",
            "a = \"b\" => { f(1) } _ => g::<A, B>()",
        ),
    ] {
        assert!(same(&select(old), &select(new)), "{old}");
    }
    for (old, new) in [
        ("unix => { 1 } _ => 2", "unix => 1, _ => 2"),
        ("unix => 1, _ => 2", "unix => 1, _ => 2,"),
        ("unix => { 1 }, _ => 2", "unix => { 1 } _ => 2"),
        ("unix => 1, _ => 2", "windows => 1, _ => 2"),
        ("unix => 1, _ => 2", "unix => 2, _ => 1"),
        ("unix => { use b; } _ => {}", "unix => { use a; } _ => {}"),
    ] {
        assert!(!same(&select(old), &select(new)), "{old}");
    }
    let local = |body: &str| format!("macro_rules! cfg_select {{ ($($t:tt)*) => {{}} }} {}", select(body));
    assert!(!same(&local("_ => { f(1,) }"), &local("_ => { f(1) }")));
}

/// No macro reads the list of the first derive. A derive can read the attributes behind it.
#[test]
fn only_the_first_derive_list_is_free() {
    let same = |a: &'static [u8], b: &'static [u8]| {
        macro_tokens::preserved(&parse(a, Edition::E2021), &parse(b, Edition::E2021), Edition::E2021)
    };
    assert!(same(
        b"#[derive(A, B)] #[serde(x)] struct S;",
        b"#[derive(A, B,)] #[serde(x)] struct S;"
    ));
    for (old, new) in [
        (
            b"#[derive(A)] #[derive(B)] struct S;".as_slice(),
            b"#[derive(A)] #[derive(B,)] struct S;".as_slice(),
        ),
        (
            b"#[serde(x)] #[derive(B)] struct S;",
            b"#[serde(x)] #[derive(B,)] struct S;",
        ),
        (b"#[derive(A, B)] struct S;", b"#[derive(B, A)] struct S;"),
        (
            b"use x::derive; #[derive(A)] struct S;",
            b"use x::derive; #[derive(A,)] struct S;",
        ),
    ] {
        assert!(!same(old, new));
    }
}

/// The compiler reads the list of a `cfg_attr` attribute. Another macro can read the attributes that the list adds.
#[test]
fn a_conditional_list_of_built_in_attributes_can_lose_its_comma() {
    let same = |a: &'static [u8], b: &'static [u8]| {
        macro_tokens::preserved(&parse(a, Edition::E2021), &parse(b, Edition::E2021), Edition::E2021)
    };
    let built_in = b"#[cfg_attr(x, doc(hidden), inline)] fn f() {}";
    assert!(same(b"#[cfg_attr(x, doc(hidden), inline,)] fn f() {}", built_in));
    assert!(!same(b"#[cfg_attr(x, inline, doc(hidden))] fn f() {}", built_in));
    let other = b"#[cfg_attr(x, inline, observe)] fn f() {}";
    assert!(!same(b"#[cfg_attr(x, inline, observe,)] fn f() {}", other));
}

/// These spellings have no effect on the program. A broader comparison could hide a lost value, macro or line break.
#[test]
fn tree_comparison_accepts_only_spellings_without_effect() {
    let same = |a: &'static str, b: &'static str| {
        let [a, b] = [a, b].map(|s| parse(s.as_bytes(), Edition::E2021));
        assert!(a.diagnostics().is_empty() && b.diagnostics().is_empty());
        format_tree::equivalent(&a, &b)
    };
    for (old, new) in [
        (
            "fn f() { while a {}; 'a: for b in c {}; }",
            "fn f() { while a {} 'a: for b in c {} }",
        ),
        ("fn f() { loop { break }; }", "fn f() { loop { break } }"),
        ("fn f() { g(|| m! { b }); }", "fn f() { g(|| { m! { b } }); }"),
        ("fn f() { g(|| async { b }); }", "fn f() { g(|| { async { b } }); }"),
        ("fn f() { g(|| return a); }", "fn f() { g(|| { return a; }); }"),
        ("fn f() { g(|| 'a: loop {}); }", "fn f() { g(|| { 'a: loop {} }); }"),
        (
            "fn f() { match a { A => { 'a: loop {} } _ => { const { b } } } }",
            "fn f() { match a { A => 'a: loop {}, _ => const { b } } }",
        ),
        (
            "fn f() { match a { A => { loop {}; } _ => b } }",
            "fn f() { match a { A => loop {}, _ => b } }",
        ),
        (
            "#[cfg(x)] extern crate b; pub extern crate a;",
            "pub extern crate a; #[cfg(x)] extern crate b;",
        ),
        ("/// a \nfn f() {}", "/// a\nfn f() {}"),
        ("/// a \nuse b;", "/// a\nuse b;"),
        ("pub(in a /* c */) use b;", "pub(in a) use b; /* c */"),
        ("pub(in crate) fn f() {}", "pub(crate) fn f() {}"),
        ("pub(in self) use a;", "pub(self) use a;"),
        ("pub(in super) extern crate a;", "pub(super) extern crate a;"),
        ("use a::{b as b, c as r#c};", "use a::{b, c};"),
        ("fn f() { S { a: a, #[x] r#b: r#b } }", "fn f() { S { a, #[x] r#b } }"),
    ] {
        assert!(same(old, new), "{old}");
    }
    for (old, new) in [
        ("fn f() { loop { break 5 }; }", "fn f() { loop { break 5 } }"),
        ("fn f() { unsafe { a() }; }", "fn f() { unsafe { a() } }"),
        ("fn f() { g(|| { return a; }); }", "fn f() { g(|| { return; }); }"),
        (
            "fn f() { g(|| { loop { break 5 }; }); }",
            "fn f() { g(|| loop { break 5 }); }",
        ),
        (
            "fn f() { match a { _ => { 'a: loop {} } } }",
            "fn f() { match a { _ => 'b: loop {} } }",
        ),
        (
            "fn f() { match a { _ => { 'a: loop {} } } }",
            "fn f() { match a { _ => loop {} } }",
        ),
        (
            "fn f() { match a { _ => { const { b }; } } }",
            "fn f() { match a { _ => const { b } } }",
        ),
        (
            "#[macro_use] extern crate b; extern crate a;",
            "extern crate a; #[macro_use] extern crate b;",
        ),
        ("/// a  \nfn f() {}", "/// a\nfn f() {}"),
        ("/// a  \nuse b;", "/// a\nuse b;"),
        ("pub(in crate) fn f() {}", "pub(self) fn f() {}"),
        ("pub(in crate) use a;", "pub use a;"),
        ("use a::b as c;", "use a::b;"),
        ("use a::b as _;", "use a::b;"),
        ("use ::{a, b};", "use {a, b};"),
        ("fn f() { S { a: b } }", "fn f() { S { a } }"),
        ("fn f() { S { a: a::<u8> } }", "fn f() { S { a } }"),
        ("fn f() { S { a: #[x] a } }", "fn f() { S { a } }"),
        ("fn f() { let S { a: a } = b; }", "fn f() { let S { a } = b; }"),
    ] {
        assert!(!same(old, new), "{old}");
    }
    let [root, bare] = ["use ::{a, b}; use ::*;", "use {a, b}; use *;"].map(|s| parse(s.as_bytes(), Edition::E2015));
    assert!(format_tree::equivalent(&root, &bare));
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
        &tree(b"fn f(){call(|| { while ready { tick(); }; });}")
    ));
    for changed in [
        b"fn f(){call(|| { while pending { tick(); } });}".as_slice(),
        b"fn f(){call(|| { while ready { break; } });}",
        b"fn f(){call(|| { stop(); while ready { tick(); } });}",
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
            exact: 808,
            compiler: 45,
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
