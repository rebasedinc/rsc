//! The type of an expression and the facts about it that the crate states. `«` and `»` mark the expression of a case.
//! Each answer follows from the rules of the language, written by hand. An unknown part gives no answer, so a rule can
//! stay silent.

use rsc_analysis::{SelfKind, Ty, Typed, Types};
use rsc_resolve::{Crate, Input};
use rsc_syntax::{Edition, NodeKind as N, SyntaxNode};

fn ask<T>(marked: &str, question: impl FnOnce(&Types<'_>, &Typed<'_, '_>, SyntaxNode<'_>) -> T) -> T {
    ask_in(Edition::E2024, marked, question)
}

fn ask_in<T>(
    edition: Edition,
    marked: &str,
    question: impl FnOnce(&Types<'_>, &Typed<'_, '_>, SyntaxNode<'_>) -> T,
) -> T {
    let (before, rest) = marked.split_once('«').expect("a start mark");
    let (value, after) = rest.split_once('»').expect("an end mark");
    let source = [before, value, after].concat();
    let range = before.len()..before.len() + value.len();
    let input = Input {
        edition,
        crates: &["dependency"],
        cfg: &|key, value| Some(key == "target_pointer_width" && value == Some("32")),
    };
    let facts = Crate::read("lib.rs", &input, &mut |path: &str| {
        (path == "lib.rs").then_some(source.as_bytes())
    });
    let root = facts.files().next().expect("the root file").1.root();
    let nodes = || {
        root.descendants()
            .filter(|n| n.range().start <= range.start && range.end <= n.range().end)
    };
    let function = nodes()
        .filter(|n| n.kind() == N::Item && n.tokens().any(|(_, r)| source.get(r) == Some("fn")))
        .last()
        .expect("a function");
    let expression = nodes()
        .find(|n| n.range() == range && n.kind() != N::Statement)
        .expect("a marked expression");
    let types = Types::new(&facts);
    let typed = Typed::of(&types, 0, &function.range()).expect("a function with a body");
    question(&types, &typed, expression)
}

fn std(name: &'static str, args: &[Ty]) -> Ty {
    Ty::Std(name, args.to_vec())
}

/// A wrong type makes a rule report correct code. A branch that never ends takes the type of the others.
#[test]
fn types() {
    let byte = || std("u8", &[]);
    let cases = [
        ("fn f() { let x = «None»; }", std("Option", &[Ty::Unknown])),
        ("struct None; fn f() { let x = «None»; }", Ty::Local(0, 0, Vec::new())),
        (
            "struct Some(u8); fn f() { let x = «Some(1)»; }",
            Ty::Local(0, 0, Vec::new()),
        ),
        (
            "enum L { None } use L::*; fn f() { let x = «None»; }",
            Ty::Local(0, 0, Vec::new()),
        ),
        (
            "fn f(c: bool) { let x = «if c { None } else { Some(1u8) }»; }",
            std("Option", &[byte()]),
        ),
        ("fn f(c: bool) { let x = «if c { return; } else { 1u8 }»; }", byte()),
        (
            "macro_rules! out { () => { return } } fn f(c: bool) { let x = «if c { out!(); } else { 1u8 }»; }",
            byte(),
        ),
        (
            "macro_rules! out { () => { return } } fn f(c: bool) { let x = «if c { out!(); } else { out!() }»; }",
            Ty::Unknown,
        ),
        (
            "fn f(c: bool) { let x = «if c { dbg!(c); } else {}»; }",
            Ty::Tuple(Vec::new()),
        ),
        (
            "fn f(c: u8) { let x = «match c { 0 => { dependency::call(); } _ => dependency::value() }»; }",
            Ty::Unknown,
        ),
        ("struct S<T> { a: T } fn f(s: S<u8>) { let x = «s.a»; }", byte()),
        (
            "fn f(r: Result<u8, ()>) -> Result<(), ()> { let x = «r?»; Ok(()) }",
            byte(),
        ),
        ("fn f<T>(a: T) { let x = «a»; }", Ty::Param("T".into())),
        ("fn f(a: dependency::Value) { let x = «a»; }", Ty::Unknown),
        (
            "fn f() { #[cfg(all())] let a = 1u8; #[cfg(any())] let a = None; let x = «a»; }",
            byte(),
        ),
        (
            "fn f() { let x = «{ #[cfg(all())] { 1u8 } #[cfg(any())] f(); }»; }",
            byte(),
        ),
        // An argument of a standard macro is code of the function. A macro of the crate reads its input in its own way.
        ("fn f(a: u8) { println!(\"{}\", «a»); }", byte()),
        ("fn f(a: u8) { assert!({ fn g() {} «a» == 1 }); }", byte()),
        ("fn g() -> u8 { 1 } fn f() { «vec![g(), 2]»; }", std("Vec", &[byte()])),
        (
            "macro_rules! vec { ($a:expr) => { 1u16 } } fn f(a: u8) { «vec![a]»; }",
            Ty::Unknown,
        ),
        ("fn f(a: u8) { «dbg!(a)»; }", byte()),
        ("fn f(a: u8) { «dbg!(a, a)»; }", Ty::Tuple(vec![byte(), byte()])),
        (
            "fn f(a: &[u8; 2]) { let [x, ..] = a; let y = «x»; }",
            Ty::Ref(false, Box::new(byte())),
        ),
        ("fn f(a: &u8, b: u8) { let x = «a + b»; }", byte()),
        ("fn f(a: String, b: &str) { let x = «a + b»; }", std("String", &[])),
        (
            "use std::collections::HashMap; fn f(a: HashMap<u8, bool>) { let x = «a[&1]»; }",
            std("bool", &[]),
        ),
        (
            "use std::rc::*; fn f(a: Weak<u8>) { let x = «a»; }",
            std("Weak", &[byte()]),
        ),
        (
            "mod m { pub struct Weak; } use m::*; fn f(a: Weak) { let x = «a»; }",
            Ty::Local(0, 8, Vec::new()),
        ),
        ("fn f<const N: u8>() { «N»; }", byte()),
        ("struct S; impl S { const N: u8 = 1; } fn f() { «S::N»; }", byte()),
        ("fn f() { let g = |a: u8| «a»; }", byte()),
    ];
    for (source, expected) in cases {
        let found = ask(source, |_, typed, n| typed.ty(n));
        assert_eq!(found.unwrap_or(Ty::Unknown), expected, "{source}");
    }
}

/// Contract: an operator gives the type that its implementation in the library or in the crate states. A path to a
/// function of a standard type names the function of the library before one of a trait of the crate. Defect: a rule
/// takes the result of `TcpStream::shutdown` for the `()` of a trait function (ureq 3.5.2).
#[test]
fn results() {
    let byte = || std("u8", &[]);
    let cases = [
        ("fn f(a: Wrapping<u8>) { «a * a»; }", std("Wrapping", &[byte()])),
        ("fn f(a: Duration) { «a * 2»; }", std("Duration", &[])),
        ("fn f(a: Instant, b: Instant) { «a - b»; }", Ty::Unknown),
        ("fn f(a: u8, b: NonZeroU8) { «a / b»; }", byte()),
        ("fn f(a: f16) { «a * 2.0»; }", std("f16", &[])),
        (
            "struct S; impl Add for S { type Output = u8; } fn f(a: S, b: S) { «a + b»; }",
            byte(),
        ),
        ("fn f(a: u8) { «a.wrapping_mul(3)»; }", byte()),
        ("fn f(a: u8) { «a.ilog2()»; }", std("u32", &[])),
        ("fn f(a: f32) { «a.is_nan()»; }", std("bool", &[])),
        ("fn f() { «size_of::<u8>()»; }", std("usize", &[])),
        ("fn f(a: u8) { «std::hint::black_box(a)»; }", byte()),
        (
            "trait Zero { fn zero() -> Self; } impl Zero for u8 { fn zero() -> Self { 0 } } fn f() { «u8::zero()»; }",
            byte(),
        ),
        (
            "trait Stop { fn halt(&self); } impl Stop for TcpStream { fn halt(&self) { «TcpStream::halt(self)»; } }",
            Ty::Tuple(vec![]),
        ),
        (
            "trait Stop { fn shutdown(&self); } impl Stop for TcpStream { fn shutdown(&self) { «TcpStream::shutdown(self)»; } }",
            Ty::Unknown,
        ),
        (
            "trait Stop { fn shutdown(&self); } impl Stop for TcpStream { fn shutdown(&self) { «self.shutdown()»; } }",
            Ty::Unknown,
        ),
        (
            "trait Power { fn pow(self) -> bool; } impl Power for u8 { fn pow(self) -> bool { «u8::pow(self)» } }",
            byte(),
        ),
    ];
    let uses = "use std::{net::TcpStream, num::{NonZeroU8, Wrapping}, ops::Add, time::{Duration, Instant}};";
    for (source, expected) in cases {
        let found = ask(&format!("{uses} {source}"), |_, typed, n| typed.ty(n));
        assert_eq!(found.unwrap_or(Ty::Unknown), expected, "{source}");
    }
}

/// Contract: a method, a constant and a range of the standard library give the type that its documentation states for
/// the type of the receiver. Defect: a rule on an iterator, a map or a borrowed path reports another type, or it misses
/// a chain.
#[test]
fn standard_library() {
    let byte = || std("u8", &[]);
    let text = || std("str", &[]);
    let shared = |ty| Ty::Ref(false, Box::new(ty));
    let items = |ty| std("Iterator", &[ty]);
    let option = |ty| std("Option", &[ty]);
    let map = "use std::collections::HashMap; fn f(mut a: HashMap<u8, bool>) { ";
    let pair = || Ty::Tuple(vec![byte(), std("bool", &[])]);
    let borrowed = || Ty::Tuple(vec![shared(byte()), shared(std("bool", &[]))]);
    let cases = [
        ("fn f(a: Vec<u8>) { «a.into_iter()»; }", items(byte())),
        ("fn f(a: &Vec<u8>) { «a.into_iter()»; }", items(shared(byte()))),
        ("fn f(a: [u8; 2]) { «a.into_iter()»; }", items(byte())),
        (&format!("{map} «a.into_iter()»; }}"), items(pair())),
        (&format!("{map} «(&a).into_iter()»; }}"), items(borrowed())),
        (&format!("{map} «a.iter()»; }}"), items(borrowed())),
        (&format!("{map} «a.into_values()»; }}"), items(std("bool", &[]))),
        ("fn f(a: &[u8]) { «a.iter().rev().next()»; }", option(shared(byte()))),
        (
            "use std::{iter::Peekable, str::Chars}; struct S<'a>(Peekable<Chars<'a>>); fn f(mut a: S<'_>) { «a.0.peek()»; }",
            option(shared(std("char", &[]))),
        ),
        ("fn f(mut a: std::vec::IntoIter<u8>) { «a.next()»; }", option(byte())),
        ("fn f(a: &str) { «a.chars().map(g)»; }", items(Ty::Unknown)),
        ("fn f(a: impl Iterator<Item = u8>) { «a»; }", items(byte())),
        (
            "trait Iterator {} fn f(a: impl Iterator<Item = u8>) { «a»; }",
            Ty::Unknown,
        ),
        ("fn f(a: u8) { «0..a»; }", std("Range", &[byte()])),
        ("fn f(a: u8) { «(1..=a).next_back()»; }", option(byte())),
        ("fn f() { «u8::MAX»; }", byte()),
        ("fn f() { «u8::BITS»; }", std("u32", &[])),
        ("fn f() { «None::<u8>»; }", option(byte())),
        ("fn f(a: u8) { «a.checked_add(1)»; }", option(byte())),
        ("fn f(a: Option<u8>) { «a.map(g)»; }", option(Ty::Unknown)),
        ("fn f(a: Option<String>) { «a.as_deref()»; }", option(shared(text()))),
        ("fn f(a: &str) { «a.to_owned()»; }", std("String", &[])),
        ("fn f(a: &&str) { «a.to_owned()»; }", shared(text())),
        ("fn f(a: &std::path::Path) { «a.to_owned()»; }", std("PathBuf", &[])),
        (
            "fn f(a: std::ffi::CString) { «a.as_c_str()»; }",
            shared(std("CStr", &[])),
        ),
        ("fn f() { «std::borrow::Cow::from(\"a\")»; }", std("Cow", &[text()])),
        ("fn f(a: String) { «std::borrow::Cow::from(a)»; }", Ty::Unknown),
        ("fn f(a: String) { «String::as_str(&a)»; }", shared(text())),
        ("fn f() { «b\"a\"»; }", shared(Ty::Array(Box::new(byte()), None))),
        ("fn g<T>(a: T) -> T { a } fn f(a: u8) { «g(a)»; }", byte()),
        (
            "fn g<T>(a: u8) -> Vec<T> { g(a) } fn f() { «g::<u8>(1)»; }",
            std("Vec", &[byte()]),
        ),
        ("struct S { a: u8 } fn f() { «vec![S { a: 1 }][0].a»; }", byte()),
        (
            "struct S; trait T { fn t(&self) -> u8; } impl T for S { fn t(&self) -> u8 { 1 } } fn f(a: S) { «a.t()»; }",
            byte(),
        ),
        (
            "#[derive(Clone)] struct S; fn f(a: &Option<S>) { «a.clone()»; }",
            option(Ty::Local(0, 0, Vec::new())),
        ),
        ("struct S; fn f(a: &Option<S>) { «a.clone()»; }", Ty::Unknown),
        ("fn f(a: &str) { «a.clone()»; }", shared(text())),
        (
            "fn f(a: &str) { «a.parse::<u8>()»; }",
            std("Result", &[byte(), std("ParseIntError", &[])]),
        ),
        ("fn f(a: std::rc::Rc<String>) { «a.as_str()»; }", shared(text())),
        (
            "fn f(a: std::rc::Weak<u8>) { «a.upgrade()»; }",
            option(std("Rc", &[byte()])),
        ),
        (
            "fn f(a: std::cell::RefCell<u8>) { «a.borrow()»; }",
            std("Ref", &[byte()]),
        ),
        (
            "fn f(a: std::sync::Mutex<u8>) { «a.lock()»; }",
            std("Result", &[std("MutexGuard", &[byte()]), Ty::Unknown]),
        ),
        (
            &format!("{map} «a.entry(1).or_default()»; }}"),
            Ty::Ref(true, Box::new(std("bool", &[]))),
        ),
        ("fn f(a: *const u8) { «a.cast_mut()»; }", std("*mut", &[byte()])),
    ];
    for (source, expected) in cases {
        let found = ask(source, |_, typed, n| typed.ty(n));
        assert_eq!(found.unwrap_or(Ty::Unknown), expected, "{source}");
    }
    // Before the edition 2021, `into_iter` on an array gives references.
    let old = ask_in(
        Edition::E2018,
        "fn f(a: [u8; 2]) { «a.into_iter()»; }",
        |_, typed, n| typed.ty(n),
    );
    assert_eq!(old, Some(items(shared(byte()))));
}

/// Contract: `receives` tells how a method takes its receiver, `origin` follows a local without a stated type to its
/// value, and `qualifier` names the type before the last name of a path. Defect: a rule deletes a borrow that a method
/// needs, or reads the value of a local that states another type.
#[test]
fn uses() {
    let receives = [
        ("fn f(a: Vec<u8>) { «a.iter()»; }", "next", Some(SelfKind::Exclusive)),
        ("fn f(a: Vec<u8>) { «a.iter()»; }", "count", Some(SelfKind::Value)),
        ("fn f(a: Option<u8>) { «a»; }", "take", Some(SelfKind::Exclusive)),
        (
            "struct S; impl S { fn take(self) {} } fn f(a: S) { «a»; }",
            "take",
            Some(SelfKind::Value),
        ),
        ("fn f(a: dependency::Value) { «a»; }", "take", None),
    ];
    for (source, name, expected) in receives {
        let found = ask(source, |_, typed, n| typed.receives(&typed.ty(n)?, name));
        assert_eq!(found, expected, "{source}");
    }
    let origins = [
        ("fn f() { let a = 1; let b = (a); «b»; }", Some("1")),
        ("fn f() { let a: u8 = 1; «a»; }", None),
        ("fn f(a: u8) { «a»; }", None),
    ];
    for (source, expected) in origins {
        let found = ask(source, |_, typed, n| typed.digits(n).map(str::to_owned));
        assert_eq!(found.as_deref(), expected, "{source}");
    }
    let owner = ask("fn f() { «String::as_str»; }", |_, typed, n| typed.qualifier(n));
    assert_eq!(owner, std("String", &[]));
}

/// An edit that moves an expression into a closure loses an adjustment of the compiler. The compiler borrows a reference
/// again at each place that states one.
#[test]
fn coercions() {
    let cases = [
        ("fn g(a: &[u8]) {} fn f(a: &[u8; 2]) { g(«a»); }", Some(true)),
        ("fn g(a: &[u8]) {} fn f(a: &[u8]) { g(«a»); }", Some(true)),
        ("fn g(a: Vec<u8>) {} fn f(a: Vec<u8>) { g(«a»); }", Some(false)),
        ("fn g(a: &str) {} fn f(a: &String) { g(«a»); }", Some(true)),
        ("fn g<T>(a: T) {} fn f(a: String) { g(«a»); }", Some(false)),
        ("fn f(a: &u8) { dependency::call(«a»); }", None),
        (
            "fn f(a: &'static [u8; 2]) -> Option<&'static [u8]> { «Some(a)» }",
            Some(true),
        ),
        (
            "fn f(a: &[u8; 2]) -> &[u8] { #[cfg(all())] { «a» } #[cfg(any())] { a } }",
            Some(true),
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(ask(source, |_, typed, n| typed.coerces(n)), expected, "{source}");
    }
}

/// An edit that moves a value over such a drop changes the behavior.
#[test]
fn drops() {
    let cases = [
        ("struct S; fn f(a: S) { «a»; }", Some(false)),
        ("fn f(a: Vec<Option<String>>) { «a»; }", Some(false)),
        (
            "struct S; impl Drop for S { fn drop(&mut self) {} } fn f(a: Vec<Option<S>>) { «a»; }",
            Some(true),
        ),
        (
            "struct S; impl Drop for S { fn drop(&mut self) {} } struct T(u8, S); fn f(a: T) { «a»; }",
            Some(true),
        ),
        (
            "struct S; impl Drop for S { fn drop(&mut self) {} } fn f(a: &S) { «a»; }",
            Some(false),
        ),
        ("fn f(a: Option<std::fs::File>) { «a»; }", Some(true)),
        ("fn f<T>(a: Vec<T>) { «a»; }", Some(true)),
        ("fn f(a: dependency::Guard) { «a»; }", None),
    ];
    for (source, expected) in cases {
        let found = ask(source, |_, typed, n| typed.significant_drop(&typed.ty(n)?));
        assert_eq!(found, expected, "{source}");
    }
    // Only the compiler counts the drop of a `HashSet` as an effect.
    let set = "struct S(std::collections::HashSet<u8>); fn f(a: S) { «a»; }";
    let found = ask(set, |_, typed, n| {
        let ty = typed.ty(n)?;
        Some((typed.significant_drop(&ty), typed.ordered_drop(&ty)))
    });
    assert_eq!(found, Some((Some(true), Some(false))));
}

/// A trait of the crate with the name of a standard trait has other methods.
#[test]
fn traits() {
    let cases = [
        ("fn f(a: impl Iterator<Item = u8>) { «a»; }", "std::iter::Iterator"),
        (
            "fn f<T: ExactSizeIterator>(a: T) { «a»; }",
            "std::iter::ExactSizeIterator",
        ),
        ("fn f<T>(a: T) where T: std::io::Read + Send { «a»; }", "std::io::Read"),
        ("fn f(a: Box<dyn std::io::Write>) { «a»; }", "std::io::Write"),
        ("trait Iterator {} fn f(a: impl Iterator) { «a»; }", ""),
        ("fn f(a: Vec<u8>) { «a»; }", ""),
    ];
    for (source, expected) in cases {
        assert_eq!(
            ask(source, |_, typed, n| typed.traits(n)).join(" "),
            expected,
            "{source}"
        );
    }
}

/// A rule reads the implementations that the crate writes or derives. A trait with the same name in the crate is
/// another trait.
#[test]
fn implementations() {
    let cases = [
        ("#[derive(Clone)] struct S; fn f(a: S) { «a»; }", true),
        (
            "struct S; impl Clone for S { fn clone(&self) -> S { S } } fn f(a: S) { «a»; }",
            true,
        ),
        ("struct S; fn f(a: S) { «a»; }", false),
        (
            "trait Clone {} struct S; impl Clone for S {} fn f(a: S) { «a»; }",
            false,
        ),
    ];
    for (source, expected) in cases {
        let found = ask(source, |types, typed, n| {
            Some(types.implements(&typed.ty(n)?, "clone::Clone"))
        });
        assert_eq!(found, Some(expected), "{source}");
    }
}

/// Contract: a method belongs to the type that has it, also behind `Deref`, and `clone` of a type without `Copy` gives
/// no copy. Defect: a rule names another type, or it deletes a `clone` that the code needs.
#[test]
fn selections() {
    let cases = [
        (
            "fn f(a: std::rc::Rc<Vec<u8>>) { «a»; }",
            "push",
            Some((std("Vec", &[std("u8", &[])]), true)),
        ),
        ("fn f(a: &String) { «a»; }", "clone", Some((std("String", &[]), false))),
        (
            "struct S; impl S { fn clone(&self) -> u8 { 1 } } fn f(a: S) { «a»; }",
            "clone",
            Some((Ty::Local(0, 0, Vec::new()), true)),
        ),
        ("fn f(a: dependency::Value) { «a»; }", "clone", None),
    ];
    for (source, name, expected) in cases {
        let found = ask(source, |_, typed, n| typed.method(&typed.ty(n)?, name));
        assert_eq!(found.map(|m| (m.own, m.inherent)), expected, "{source}");
    }
    let copies = [
        ("fn f(a: &u8) { «a»; }", Some((std("u8", &[]), 1))),
        ("fn f(a: std::cell::Ref<'_, u8>) { «a»; }", Some((std("u8", &[]), 1))),
        ("fn f(a: &&u8) { «a»; }", None),
        ("fn f(a: std::rc::Rc<u8>) { «a»; }", None),
        ("#[derive(Clone)] struct S; fn f(a: S) { «a»; }", None),
    ];
    for (source, expected) in copies {
        let found = ask(source, |_, typed, n| typed.copied_clone(&typed.ty(n)?));
        assert_eq!(found, expected, "{source}");
    }
}

/// Contract: a constant expression has the value that the pinned Clippy computes. It computes none for `-128_i8`, for
/// a `static` or for an overflow. The type drops the bits that a shift moves out. Defect: a rule reports a comparison
/// that has two results.
#[test]
fn constants() {
    let integers = [
        ("fn f() { «1 + 2 * 3»; }", Some(7)),
        ("fn f() { «!0_u8»; }", Some(255)),
        ("fn f() { «0x81_u8 << 1»; }", Some(2)),
        ("fn f() { «0x41_i8 << 1»; }", Some(-126)),
        ("fn f() { «200_u8 + 100»; }", None),
        ("fn f() { «b'a'»; }", Some(97)),
        ("fn f() { «u16::BITS»; }", Some(16)),
        ("fn f() { «if 1 > 2 { 3 } else { 4 }»; }", Some(4)),
        ("fn f() { «*&5»; }", Some(5)),
        ("fn f() { «[1, 2][1]»; }", None),
        ("const N: u8 = 4; fn f() { «{ N - 1 }»; }", Some(3)),
        ("const N: u8 = 0x81 << 1; fn f() { «N»; }", Some(2)),
        ("fn f() { «i8::MIN»; }", Some(-128)),
        ("fn f() { «usize::MAX»; }", Some(u32::MAX.into())),
        ("fn f() { «isize::MIN»; }", Some(i32::MIN.into())),
        ("fn f() { «std::i8::MIN»; }", Some(-128)),
        ("mod i8 { pub const MIN: u8 = 1; } fn f() { «i8::MIN»; }", Some(1)),
        ("fn f() { «-128_i8»; }", None),
        ("static N: u8 = 4; fn f() { «N»; }", None),
        ("fn f(a: u8) { «a + 1»; }", None),
        ("fn f() { «1 << 200»; }", None),
    ];
    for (source, expected) in integers {
        assert_eq!(ask(source, |_, typed, n| typed.integer(n)), expected, "{source}");
    }
    let truths = [
        ("fn f() { «2 > 1 && !false»; }", Some(true)),
        ("fn f() { «1.5 < 2.5»; }", Some(true)),
        ("fn f() { «'a' == 'b'»; }", Some(false)),
        ("fn f(a: bool) { «false && a»; }", Some(false)),
        ("fn f(a: bool) { «a && false»; }", None),
    ];
    for (source, expected) in truths {
        assert_eq!(ask(source, |_, typed, n| typed.truth(n)), expected, "{source}");
    }
    let limits = |name| ask("fn f() { «1»; }", |_, typed, _| typed.limits(&std(name, &[])));
    assert_eq!(
        [limits("i8"), limits("u8"), limits("f32")],
        [Some((-128, 127)), Some((0, 255)), None]
    );
}

/// Contract: a value that only the expression decides is fixed. A constant of the crate and the size of the target can
/// change it. Defect: a rule reports code that is right for another configuration.
#[test]
fn fixed() {
    let cases = [
        ("fn f() { «1 + u8::MAX»; }", true),
        ("fn f() { «usize::MIN»; }", true),
        ("fn f() { «usize::MAX»; }", false),
        ("const N: u8 = 4; fn f() { «N + 1»; }", false),
        ("fn f(a: u8) { «a»; }", false),
    ];
    for (source, expected) in cases {
        assert_eq!(
            ask(source, |_, typed, n| Some(typed.fixed(n))),
            Some(expected),
            "{source}"
        );
    }
}

/// Contract: a number has the name of its type, or the open name that rustc prints. Defect: a rule reads a type of the
/// crate as a number.
#[test]
fn numbers() {
    let cases = [
        ("fn f(a: u8) { «a + 1»; }", Some("u8")),
        ("fn f(a: &u8) { «1 & *a»; }", Some("u8")),
        ("fn f(a: &&f32) { «a»; }", Some("f32")),
        ("fn f() { «1 + 2»; }", Some("{integer}")),
        ("fn f() { let a = 1.5; «-a»; }", Some("{float}")),
        ("struct S; fn f(a: S) { «a»; }", None),
        ("fn f(a: dependency::Value) { «a + 1»; }", None),
    ];
    for (source, expected) in cases {
        assert_eq!(ask(source, |_, typed, n| typed.number(n)), expected, "{source}");
    }
}

/// Contract: the library and the crate decide whether an operator takes two types. An unknown type decides nothing.
/// Defect: an edit does not compile.
#[test]
fn operators() {
    let own = "#[derive(PartialEq)] struct S; impl std::ops::Add<u8> for S { type Output = u16; } fn f(a: S) { «a»; }";
    let shared = |ty: Ty| Ty::Ref(false, Box::new(ty));
    let vector = |item| std("Vec", &[std(item, &[])]);
    let [byte, wide, text] = ["u8", "u16", "str"].map(|name| std(name, &[]));
    let cases = [
        (byte.clone(), "ops::Add", shared(byte.clone()), Some(true)),
        (byte.clone(), "ops::Add", wide.clone(), Some(false)),
        (byte.clone(), "ops::Shl", wide.clone(), Some(true)),
        (byte.clone(), "cmp::PartialEq", shared(byte.clone()), Some(false)),
        (std("String", &[]), "cmp::PartialEq", shared(text.clone()), Some(true)),
        (std("String", &[]), "ops::AddAssign", shared(text), Some(true)),
        (vector("u8"), "cmp::PartialEq", vector("u8"), Some(true)),
        (vector("u8"), "cmp::PartialEq", byte.clone(), None),
        (Ty::Unknown, "ops::Add", byte.clone(), None),
    ];
    for (a, path, b, expected) in cases {
        assert_eq!(
            ask(own, |types, _, _| types.operates(&a, path, &b)),
            expected,
            "{a:?} {path} {b:?}"
        );
    }
    let found = ask(own, |types, typed, n| {
        let ty = typed.ty(n)?;
        let fits =
            [("ops::Add", &byte), ("ops::Add", &wide), ("cmp::PartialEq", &ty)].map(|(p, b)| types.operates(&ty, p, b));
        Some((fits, types.operated(&ty, "ops::Add", &byte)))
    });
    assert_eq!(found, Some(([Some(true), Some(false), Some(true)], Some(wide))));
}

/// Contract: a shared reference to a cell changes its value, but not through a pointer in the type. `From` holds where
/// the language or the crate states it. Defect: an edit does not compile, or it changes the behavior.
#[test]
fn conversions() {
    let cells = [
        ("fn f(a: Option<std::cell::Cell<u8>>) { «a»; }", Some(true)),
        ("fn f(a: Vec<std::cell::Cell<u8>>) { «a»; }", Some(false)),
        ("struct S(std::cell::Cell<u8>); fn f(a: S) { «a»; }", Some(true)),
        ("fn f(a: dependency::Value) { «a»; }", None),
    ];
    for (source, expected) in cells {
        assert_eq!(
            ask(source, |_, typed, n| typed.interior(&typed.ty(n)?)),
            expected,
            "{source}"
        );
    }
    let own = "struct S; impl From<u8> for S { fn from(_: u8) -> S { S } } fn f(a: S) { «a»; }";
    let from = |from, to: Option<Ty>| {
        ask(own, |types, typed, n| {
            types.converts(&std(from, &[]), &to.or_else(|| typed.ty(n)).expect("a type"))
        })
    };
    let found = [
        from("u8", Some(std("u16", &[]))),
        from("u16", Some(std("u8", &[]))),
        from("u8", None),
        from("u16", None),
    ];
    assert_eq!(found, [true, false, true, false]);
}

/// Contract: the text of a type is the text of rustc, with the last name or the whole path of each standard type.
/// Defect: a message or an edit names a type that does not exist.
#[test]
fn displays() {
    let cases = [
        ("Vec<Option<&u8>>", "std::vec::Vec<std::option::Option<&u8>>"),
        ("Result<u8, String>", "std::result::Result<u8, std::string::String>"),
        ("std::sync::Weak<[u8]>", "std::sync::Weak<[u8]>"),
        ("std::borrow::Cow<'_, str>", "std::borrow::Cow<'_, str>"),
        ("(u8, *mut u8)", "(u8, *mut u8)"),
    ];
    for (written, whole) in cases {
        let source = format!("fn f(a: {written}) {{ «a»; }}");
        let found = ask(&source, |_, typed, n| {
            let ty = typed.ty(n)?;
            Some((typed.display(&ty)?, typed.display_paths(&ty)?))
        });
        let short = written.rsplit("::").next().expect("a name");
        assert_eq!(found, Some((short.to_owned(), whole.to_owned())), "{written}");
    }
}
