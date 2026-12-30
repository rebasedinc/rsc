//! The type of an expression and the facts about it that the crate states. `«` and `»` mark the expression of a case.
//! Each answer follows from the rules of the language, written by hand. An unknown part gives no answer, so a rule can
//! stay silent. `cargo xtask compare-types` asks the compiler about each expression of a whole project.

use std::{fs, io, path::Path};

use rsc_analysis::{
    SelfKind, Source, Ty, Typed, Types,
    store::{BadRecord, NO, Places, Record, Store},
    typed,
};
use rsc_resolve::{Input, Named, expand::Expanded};
use rsc_syntax::{Edition, NodeKind as N, SyntaxNode};

#[path = "../fuzz/check_record.rs"]
mod check_record;

fn ask<T>(marked: &str, question: impl FnOnce(&Types<'_>, &Typed<'_>, SyntaxNode<'_>) -> T) -> T {
    ask_in(Edition::E2024, marked, question)
}

fn ask_in<T>(edition: Edition, marked: &str, question: impl FnOnce(&Types<'_>, &Typed<'_>, SyntaxNode<'_>) -> T) -> T {
    ask_with(Store::standard(), edition, marked, question)
}

fn ask_with<T>(
    store: Store,
    edition: Edition,
    marked: &str,
    question: impl FnOnce(&Types<'_>, &Typed<'_>, SyntaxNode<'_>) -> T,
) -> T {
    let (before, rest) = marked.split_once('«').expect("a start mark");
    let (value, after) = rest.split_once('»').expect("an end mark");
    let source = [before, value, after].concat();
    let range = before.len()..before.len() + value.len();
    let input = Input {
        edition,
        crates: &["dependency", "used"],
        cfg: &|key, value| Some(key == "target_pointer_width" && value == Some("32")),
    };
    let load = |path: &str| (path == "lib.rs").then_some(source.as_bytes());
    let expanded = Expanded::read("case", "lib.rs", input, &store, load, || false).expect("a crate");
    let code = expanded.facts();
    let facts = expanded.written(&code);
    let root = facts.files().next().expect("the root file").1.root();
    let nodes = || {
        root.descendants()
            .filter(|n| n.range().start <= range.start && range.end <= n.range().end)
    };
    let expression = nodes()
        .find(|n| n.range() == range && n.kind() != N::Statement)
        .expect("a marked expression");
    let code = Source::new(&code);
    let types = Types::new(&facts, &code, store);
    let item = nodes()
        .fold(None, |owner, n| match n.kind() {
            N::Item => Some(n),
            N::Argument if types.moved(0, n, owner) => Some(n),
            _ => owner,
        })
        .expect("a body");
    let typed = Typed::of(&types, 0, item).expect("an item with a body");
    question(&types, &typed, expression)
}

fn std(name: &'static str, args: &[Ty]) -> Ty {
    Ty::Std(name, args.to_vec())
}

/// The standard library and the records of these crates. A crate can use the ones before it. One without a source is a
/// crate of procedural macros.
fn store_of(crates: &[(&str, &str)]) -> Store {
    let mut store = Store::standard();
    for &(name, source) in crates {
        if source.is_empty() {
            store.know(&format!("crate {name}"), NO);
            continue;
        }
        let record = check_record::with(source, &store, |_, code| typed::record(name, code, store.clone()));
        let record = record.expect("a complete record").types;
        let load = &mut |of: &str| (of == name).then_some(record.as_slice());
        let root = store.load(name, load).expect("a complete record");
        store.know(&format!("crate {name}"), root);
    }
    store
}

/// The type of the marked expression as rustc prints it.
fn shown(edition: Edition, marked: &str) -> Option<String> {
    ask_in(edition, marked, |_, typed, n| typed.display(&typed.ty(n)?))
}

/// Contract: an expression has the type that rustc gives it, or none when a part of the type is not known. Defect: a
/// rule reports correct code, or its edit does not compile.
#[test]
fn types() {
    let map = "use std::collections::HashMap; fn f(mut a: HashMap<u8, bool>) { ";
    let cases = [
        // A name of the crate hides the name of the library.
        ("fn f() { let x = «None::<u8>»; }", "Option<u8>"),
        ("fn f() { let x = «None»; }", ""),
        ("struct None; fn f() { let x = «None»; }", "None"),
        ("struct Some(u8); fn f() { let x = «Some(1)»; }", "Some"),
        ("enum L { None } use L::*; fn f() { let x = «None»; }", "L"),
        ("use std::rc::*; fn f(a: Weak<u8>) { let x = «a»; }", "Weak<u8>"),
        (
            "mod m { pub struct Weak<T>(T); } use m::*; fn f(a: Weak<bool>) { «a»; }",
            "Weak<bool>",
        ),
        // A branch that never ends takes the type of the others.
        (
            "fn f(c: bool) { let x = «if c { None } else { Some(1u8) }»; }",
            "Option<u8>",
        ),
        ("fn f(c: bool) { let x = «if c { return; } else { 1u8 }»; }", "u8"),
        (
            "macro_rules! out { () => { return } } fn f(c: bool) { let x = «if c { out!(); } else { 1u8 }»; }",
            "u8",
        ),
        (
            "macro_rules! out { () => { return } } fn f(c: bool) { let x = «if c { out!(); } else { out!() }»; }",
            "!",
        ),
        ("fn f(c: bool) { let x = «if c { dbg!(c); } else {}»; }", "()"),
        (
            "fn f(r: Result<u8, ()>) -> Result<(), ()> { let x = «r?»; Ok(()) }",
            "u8",
        ),
        ("fn f() -> Result<(), u8> { «Err(1)?»; Ok(()) }", "!"),
        (
            "#![feature(try_blocks)] fn f(r: Option<u8>) { let x: Option<u8> = «try { r? }»; }",
            "Option<u8>",
        ),
        // The configuration decides which code exists.
        (
            "fn f() { #[cfg(all())] let a = 1u8; #[cfg(any())] let a = None; let x = «a»; }",
            "u8",
        ),
        (
            "fn f() { let x = «{ #[cfg(all())] { 1u8 } #[cfg(any())] f(); }»; }",
            "u8",
        ),
        // A macro call has the type of its expansion. An argument is code of the function.
        ("fn f(a: u8) { println!(\"{}\", «a»); }", "u8"),
        ("fn f(a: u8) { assert!({ fn g() {} «a» == 1 }); }", "u8"),
        ("fn g() -> u8 { 1 } fn f() { «vec![g(), 2]»; }", "Vec<u8>"),
        (
            "macro_rules! vec { ($a:expr) => { 1u16 } } fn f(a: u8) { let x = «vec![a]»; }",
            "u16",
        ),
        ("fn f(a: u8) { «dbg!(a)»; }", "u8"),
        ("fn f(a: u8) { «dbg!(a, a)»; }", "(u8, u8)"),
        // A macro does not hide a local of its caller, but an item of a block hides each outer local.
        (
            "macro_rules! m { ($a:expr) => {{ let x = 1u8; ($a, x) }}; } fn f(x: bool) { let y = «m!(x)»; }",
            "(bool, u8)",
        ),
        ("fn f(a: u8) { { const a: bool = true; let x = «a»; } }", "bool"),
        // An impl can name its type by an alias, before the source gives the default of a parameter in it.
        (
            "trait T { fn end(self) -> u8; } impl<I, E> T for R<I, E> { fn end(self) -> u8 { 1 } } type R<I, E> = Result<I, W<E>>; enum W<A, B = A> { X(A), Y(B) } fn f(a: R<u8, u16>) { «a.end()»; }",
            "u8",
        ),
        // A path can name an item of an associated type.
        (
            "trait A { type B: C; } trait C { fn c() -> u8; } fn f<T: A>() { «<T as A>::B::c()»; }",
            "u8",
        ),
        (
            "trait A { type B: A; fn c() -> u8; } fn f<T: A>() { «T::B::B::c()»; }",
            "u8",
        ),
        // A later use decides an open type.
        ("fn f() { let mut a = Vec::new(); a.push(1u8); «a»; }", "Vec<u8>"),
        (
            "fn f(a: &str) { let b = «a.parse()»; let c: Result<u8, _> = b; }",
            "Result<u8, ParseIntError>",
        ),
        ("fn f(a: u8) { let b = [«1», a]; }", "u8"),
        ("fn f() { let a = «1.5»; }", "f64"),
        ("struct S<T> { a: T } fn f(s: S<u8>) { let x = «s.a»; }", "u8"),
        ("fn f<T>(a: T) { let x = «a»; }", "T"),
        ("fn f<const N: u8>() { «N»; }", "u8"),
        ("struct S; impl S { const N: u8 = 1; } fn f() { «S::N»; }", "u8"),
        // The header of an impl can name a constant that a later impl also has.
        (
            "struct A; struct B; impl A { const N: usize = 4; } trait T { type O; } impl T for [u8; A::N] { type O = u16; } impl B { const N: usize = 5; } fn f(a: <[u8; 4] as T>::O) { «a»; }",
            "u16",
        ),
        // An assignment can take a tuple apart, and a part of it borrows a mutable reference again.
        (
            "fn g() -> (u8, &'static mut [u16]) { todo!() } fn f(mut a: u8, mut b: &mut [u16]) { (a, b) = g(); «b[0]»; }",
            "u16",
        ),
        ("fn f() { let g = |a: u8| «a»; }", "u8"),
        ("fn f(a: &[u8; 2]) { let [x, ..] = a; let y = «x»; }", "&u8"),
        // The implementation of the operator states the result.
        ("fn f(a: &u8, b: u8) { let x = «a + b»; }", "u8"),
        ("fn f(a: String, b: &str) { let x = «a + b»; }", "String"),
        (&format!("{map} «a[&1]»; }}"), "bool"),
        (
            "use std::num::Wrapping; fn f(a: Wrapping<u8>) { «a * a»; }",
            "Wrapping<u8>",
        ),
        ("use std::time::Duration; fn f(a: Duration) { «a * 2»; }", "Duration"),
        (
            "use std::time::Instant; fn f(a: Instant, b: Instant) { «a - b»; }",
            "Duration",
        ),
        ("use std::num::NonZeroU8; fn f(a: u8, b: NonZeroU8) { «a / b»; }", "u8"),
        ("fn f(a: f16) { «a * 2.0»; }", "f16"),
        (
            "struct S; impl std::ops::Add for S { type Output = u8; } fn f(a: S, b: S) { «a + b»; }",
            "u8",
        ),
        // A function, a method and a constant of the library.
        ("fn f(a: u8) { «a.wrapping_mul(3)»; }", "u8"),
        ("fn f(a: u8) { «a.ilog2()»; }", "u32"),
        ("fn f(a: f32) { «a.is_nan()»; }", "bool"),
        ("fn f() { «size_of::<u8>()»; }", "usize"),
        ("fn f(a: u8) { «std::hint::black_box(a)»; }", "u8"),
        ("fn f() { «u8::MAX»; }", "u8"),
        ("fn f() { «u8::BITS»; }", "u32"),
        ("fn f(a: u8) { «a.checked_add(1)»; }", "Option<u8>"),
        ("fn f(a: Option<String>) { «a.as_deref()»; }", "Option<&str>"),
        ("fn f(a: &str) { «a.to_owned()»; }", "String"),
        ("fn f(a: &&str) { «a.to_owned()»; }", "&str"),
        ("fn f(a: &std::path::Path) { «a.to_owned()»; }", "PathBuf"),
        ("fn f(a: std::ffi::CString) { «a.as_c_str()»; }", "&CStr"),
        ("fn f() { «std::borrow::Cow::from(\"a\")»; }", "Cow<'_, str>"),
        (
            "fn f(a: String) { let b: std::borrow::Cow<str> = «a.into()»; }",
            "Cow<'_, str>",
        ),
        ("fn f(a: String) { «String::as_str(&a)»; }", "&str"),
        ("fn f() { «b\"a\"»; }", "&[u8; 1]"),
        ("fn f(a: std::rc::Rc<String>) { «a.as_str()»; }", "&str"),
        ("fn f(a: std::rc::Weak<u8>) { «a.upgrade()»; }", "Option<Rc<u8>>"),
        ("fn f(a: std::cell::RefCell<u8>) { «a.borrow()»; }", "Ref<'_, u8>"),
        (
            "fn f(a: std::sync::Mutex<u8>) { «a.lock()»; }",
            "Result<MutexGuard<'_, u8>, PoisonError<MutexGuard<'_, u8>>>",
        ),
        (&format!("{map} «a.entry(1).or_default()»; }}"), "&mut bool"),
        ("fn f(a: *const u8) { «a.cast_mut()»; }", "*mut u8"),
        // A method of the type comes before a method of a trait.
        (
            "trait Zero { fn zero() -> Self; } impl Zero for u8 { fn zero() -> Self { 0 } } fn f() { «u8::zero()»; }",
            "u8",
        ),
        (
            "trait Stop { fn shutdown(&self); } fn f<T: Stop>(a: std::net::TcpStream, how: std::net::Shutdown) \
             { «a.shutdown(how)»; }",
            "Result<(), Error>",
        ),
        (
            "trait Power { fn pow(self) -> bool; } impl Power for u8 { fn pow(self) -> bool { «u8::pow(self, 2)»; true } }",
            "u8",
        ),
        ("fn g<T>(a: T) -> T { a } fn f(a: u8) { «g(a)»; }", "u8"),
        ("fn g<T>(a: u8) -> Vec<T> { g(a) } fn f() { «g::<u8>(1)»; }", "Vec<u8>"),
        ("struct S { a: u8 } fn f() { «vec![S { a: 1 }][0].a»; }", "u8"),
        (
            "struct S; trait T { fn t(&self) -> u8; } impl T for S { fn t(&self) -> u8 { 1 } } fn f(a: S) { «a.t()»; }",
            "u8",
        ),
        // `clone` copies the reference when the type below has no `Clone`.
        (
            "#[derive(Clone)] struct S; fn f(a: &Option<S>) { «a.clone()»; }",
            "Option<S>",
        ),
        // The generated crates of an SDK write the whole path.
        (
            "#[derive(::std::clone::Clone)] struct S; fn f(a: &Option<S>) { «a.clone()»; }",
            "Option<S>",
        ),
        ("struct S; fn f(a: &Option<S>) { «a.clone()»; }", "&Option<S>"),
        ("fn f(a: &str) { «a.clone()»; }", "&str"),
        // The source of an unknown crate is not there. No answer depends on it.
        ("fn f(a: dependency::Value) { let x = «a»; }", ""),
        ("fn f(a: Vec<dependency::Value>) { let x = «a.len()»; }", "usize"),
        ("fn f(a: Vec<dependency::Value>) { let x = «a.first()»; }", ""),
        ("fn f() { let mut a = 1; dependency::call(&mut a); «a»; }", ""),
        ("fn f() { let a = «1»; dependency::call(a); }", ""),
        // The unknown type can have an own method that wins over the one of a trait.
        ("fn f(a: &dependency::Value) { «a.next()»; }", ""),
        ("fn f(a: &mut dependency::Value) { «a.to_string()»; }", ""),
        // A trait that is not known can have each other trait as a supertrait.
        ("fn f<T: dependency::B>(a: &T) { «a.clone()»; }", ""),
        ("trait A: dependency::B {} fn f<T: A>(a: &T) { «a.clone()»; }", ""),
        ("trait A {} fn f<T: A>(a: &T) { «a.clone()»; }", "&T"),
        // A bound of `Self` is a supertrait, with its values.
        (
            "trait A where Self: Iterator<Item = u8> {} fn f<T: A>(mut a: T) { «a.next()»; }",
            "Option<u8>",
        ),
        // A bound of an associated type holds for each user of the trait.
        (
            "trait A where Self::B: Iterator<Item = u8> { type B; fn b(&self) -> Self::B; } \
             fn f<T: A>(a: T) { «a.b().next()»; }",
            "Option<u8>",
        ),
        // An impl can name its type by an alias that holds an associated type.
        (
            "trait A { type B; } struct C<T>(T); impl<T> A for C<T> { type B = T; } \
             struct D<S: A, T = <S as A>::B>(S, T); type E<T> = D<C<T>>; \
             trait G { fn g(self) -> u8; } impl<T> G for E<T> { fn g(self) -> u8 { 1 } } \
             fn f(a: E<bool>) { «a.g()»; }",
            "u8",
        ),
        // The arguments of `...` have their own types.
        (
            "unsafe extern \"C\" { fn g(a: u8, ...); } fn f() { unsafe { g(1, «2») }; }",
            "i32",
        ),
        // An argument with a false `cfg` takes no parameter.
        ("fn g(a: u16) {} fn f() { g(#[cfg(test)] 1, «2»); }", "u16"),
        (
            "struct S; impl S { fn g(&self, a: u16) {} } fn f(s: S) { s.g(#[cfg(test)] 1, «2»); }",
            "u16",
        ),
        // An attribute macro can change the types of the items that it reads, and a function without a body needs one.
        (
            "#[dependency::bind] extern \"C\" { fn g() -> u8; } fn f() { unsafe { «g()» }; }",
            "",
        ),
        (
            "unsafe extern \"C\" { fn g() -> u8; } fn f() { unsafe { «g()» }; }",
            "u8",
        ),
        (
            "struct S; #[dependency::fill] impl S { fn g(&self) -> u8; } fn f(a: S) { «a.g()»; }",
            "",
        ),
        (
            "struct S; #[dependency::fill] impl S { fn g(&self) -> u8 { 1 } } fn f(a: S) { «a.g()»; }",
            "u8",
        ),
        // The macro of a derive has no relation to a trait of the crate with its name.
        (
            "trait Ord {} trait A { fn a(&self) -> u8 { 1 } } impl<T: std::cmp::Ord> A for T {} \
             #[derive(PartialEq, Eq, PartialOrd, Ord)] struct S; fn f(s: S) { «s.a()»; }",
            "u8",
        ),
        // A clause without a parameter does not hide the impl.
        (
            "fn f<T>() where Vec<u8>: IntoIterator { «vec![1u8].into_iter()»; }",
            "IntoIter<u8>",
        ),
        // A value of `!` becomes the expected type in `.await`.
        (
            "async fn g() -> ! { loop {} } async fn f() -> Result<u8, ()> { «g().await» }",
            "Result<u8, ()>",
        ),
        // The type behind a `dyn` is known only later.
        (
            "fn f(a: &str) -> Result<f64, String> { \
             a.parse().map_err(|e| { let x: &dyn std::fmt::Display = &e; «e»; String::new() }) }",
            "ParseFloatError",
        ),
        // A macro that is not known can bind the names of its pattern.
        (
            "fn f(a: Vec<u8>, b: u8) { dependency::take!(let K { b, .. } = a); «b»; }",
            "",
        ),
        (
            "fn f(a: Vec<u8>, b: u8) { dependency::take!(let K { b, .. } = a); «a»; }",
            "Vec<u8>",
        ),
        // A function gives another type for other arguments, also in its own body.
        (
            "fn g<T>(a: T) -> impl Iterator<Item = u8> { if false { «g(1)»; } std::iter::empty() }",
            "",
        ),
        // Two glob imports give one trait to different code.
        (
            "mod a { use crate::b::*; mod c { pub use crate::b::P; } pub use c::*; } pub use a::*; \
             mod b { pub trait P { fn p(&self) -> u8; } } mod d { use crate::P; pub trait Q: P {} } \
             fn f<T: d::Q>(a: T) { «a.p()»; }",
            "u8",
        ),
        // The argument of a constant parameter has the type of the parameter.
        ("type A = i32; fn g<const N: A>() {} fn f() { g::<«{ 3 }»>(); }", "i32"),
        (
            "macro_rules! m { ($n:expr) => { g::<{ $n }>(); [0u8; 9][$n] } } fn g<const N: i32>() {} \
             fn f() { m!(«3 + 1»); }",
            "",
        ),
        // The glob import can give the variant.
        (
            "use dependency::*; fn f(a: &Kind) { match a { Small => «Small», _ => loop {} }; }",
            "",
        ),
        ("fn f(a: &u8) { match a { b => «b» }; }", "&u8"),
        // A macro can name the trait of an impl by a type fragment.
        (
            "macro_rules! m { ($t:ty => $($u:ty),*) => { $(impl $t for $u {})* } } m!(A => u16, u32); \
             trait A { fn a(&self) -> u8 { 1 } } fn f(a: u16) { «a.a()»; }",
            "u8",
        ),
        // Code below an attribute macro has its types as written.
        ("#[dependency::main] async fn f(a: Vec<u8>) { «a.len()»; }", "usize"),
        (
            "#[dependency::keep] fn g(a: u8) -> bool { true } fn f() { «g(1)»; }",
            "bool",
        ),
        // One of the two attributes keeps its function. An unknown macro can give statements that stop.
        (
            "#[dependency::since] fn g() -> u8 { 1 } #[dependency::before] fn g() -> u8 { 1 } fn f() { «g()»; }",
            "",
        ),
        ("fn f() { let a: () = «{ dependency::call! {} }»; }", ""),
        (
            "#[dependency::async_trait] trait T { async fn g(&self) -> u8; } async fn f(a: &impl T) { «a.g().await»; }",
            "u8",
        ),
        (
            "#[dependency::async_recursion(?Send)] async fn g() -> u8 { 1 } async fn f() { «g().await»; }",
            "u8",
        ),
        (
            "#[derive(dependency::Clone)] struct S; fn f(a: &S) { «a.clone()»; }",
            "",
        ),
        ("fn f(a: &str) { «a.chars().map(g)»; }", ""),
        (
            "type R<T, E = u8> = Result<T, E>; fn g() -> R<dependency::Value> { loop {} } fn f() { «g().err()»; }",
            "Option<u8>",
        ),
        (
            "trait A { type X; } impl<T: dependency::B> A for T { type X = u8; } impl<T: dependency::B> S<T> { fn f(a: T::X) { «a»; } } struct S<T>(T);",
            "",
        ),
        (
            "trait A { type X; fn g(a: Self::X); } impl<T: dependency::B> A for T { type X = u8; fn g(a: u8) { let b: T::X = loop {}; «b»; } }",
            "",
        ),
        // What the code before an unknown call decides stays known.
        (
            "fn f(a: &[String]) { let (b, c): (Vec<_>, Vec<_>) = a.iter().map(String::as_str).partition(|b| b.is_empty()); dependency::call(&b); «c.first()»; }",
            "Option<&&str>",
        ),
        ("fn f(a: proc_macro::TokenStream) { «a.is_empty()»; }", "bool"),
        // Code in an editor can be wrong. A type without an end has no answer.
        ("type A = B; type B = A; fn f(a: A) { «a»; }", ""),
        ("type A<T> = (A<Vec<T>>, A<Box<T>>); fn f(a: A<u8>) { «a»; }", ""),
        (
            "trait A { type X; } struct S<T>(T); impl<T> A for S<T> { type X = <S<Vec<T>> as A>::X; } fn g<T>(a: S<T>) -> <S<T> as A>::X { loop {} } fn f() { «g(S(None))»; }",
            "",
        ),
        (
            "fn g<T, F: Fn(F) -> T>(a: F) -> T { loop {} } fn f() { «g(|a| a)»; }",
            "",
        ),
        ("use std::iter::Iterator::Item; fn f(a: Item) { «a»; }", ""),
        // A name of the prelude can start an import.
        (
            "use Option::{self as State, Some as Go}; fn f(a: State<u8>) { «(a, Go(1u16))»; }",
            "(Option<u8>, Option<u16>)",
        ),
        // `core::primitive` has the types that no item declares.
        (
            "use core::primitive::bool as b; fn f(a: b) { «(a, std::primitive::u8::MAX)»; }",
            "(bool, u8)",
        ),
        // Only a trait can have the item of an open type.
        ("fn f() -> Vec<u8> { «<_>::default()» }", "Vec<u8>"),
        // A macro of the tests does not hide the one of the library.
        (
            "#[cfg(any())] mod tests { macro_rules! assert_eq { ($($t:tt)*) => {} } } fn f(a: &[u8]) { assert_eq!(«a.first()», None); }",
            "Option<&u8>",
        ),
        // The value of a macro of the library that is no `macro_rules!` item.
        (
            "fn f(a: String) { let b = std::pin::pin!(a); «b.as_ref()»; }",
            "Pin<&String>",
        ),
        (
            "use std::{pin::Pin, task::*}; fn f<F: Future<Output = u8>>(a: Pin<&mut F>, b: &mut Context) -> Poll<()> { let c = ready!(a.poll(b)); «Poll::Ready(c)»; Poll::Pending }",
            "Poll<u8>",
        ),
        (
            "fn f(a: &[u8]) { let b = cfg_select! { any() => { 1u8 } _ => { a.len() } }; «b»; }",
            "usize",
        ),
        // The library makes a constant of each name, and hides the storage.
        (
            "use std::cell::Cell; thread_local! { static A: Cell<u8> = const { Cell::new(1) }; static B: u16 = 2; } fn f() { «(A.with(|a| a.get()), &B)»; }",
            "(u8, &LocalKey<u16>)",
        ),
        // A value that never comes takes the type that the code after it needs.
        (
            "fn f(c: Result<!, u8>) -> Result<u8, u8> { let y = «c?»; let z: u8 = y; Ok(z) }",
            "u8",
        ),
        (
            "async fn g() -> ! { loop {} } async fn f() { let y = «g().await»; let z: u8 = y; }",
            "u8",
        ),
        // No code runs after the loop, because the value of its `break` never comes.
        (
            "fn f(c: bool) { let x = «if c { loop { break return; }; } else { 1u8 }»; }",
            "u8",
        ),
        (
            "#[cfg_attr(not(any()), derive(Clone))] struct A; fn f(a: &A) { «a.clone()»; }",
            "A",
        ),
        (
            "#[::core::prelude::v1::derive(Clone)] struct A; fn f(a: &A) { «a.clone()»; }",
            "A",
        ),
        ("struct S(#[cfg(any())] u8, u16); fn f(s: S) { «s.0»; }", "u16"),
        // The attribute removes the whole argument that it precedes.
        (
            "struct B; impl B { fn raw(&self) -> *const u8 { loop {} } } fn g(x: *const u8, n: u8) {} fn f(b: &B) { g(#[cfg(any())] b.raw().cast_mut(), «{ b.raw().cast() }», 1); }",
            "*const u8",
        ),
        // A `::` in front of a path starts it at a crate.
        (
            "mod core { pub mod mem { pub fn take(x: &mut u8) -> bool { true } } } fn f(x: &mut u8) { «::core::mem::take(x)»; }",
            "u8",
        ),
        (
            "pub mod p { pub struct M(pub u8); mod own { pub use crate as it; } fn f(m: own::it::p::M) { «m.0»; } }",
            "u8",
        ),
        (
            "macro_rules! decl { ($n:ident) => { fn $n(x: u8) -> i32; } } unsafe extern \"C\" { decl!(g); } fn f() { «unsafe { g(1) }»; }",
            "i32",
        ),
        // The items of an `extern` block hide the names around the function.
        (
            "static G: u8 = 1; fn f() { unsafe extern \"C\" { static G: u32; } «unsafe { G }»; }",
            "u32",
        ),
        // The type of its parameter decides how rustc prints a constant.
        (
            "struct R<const C: char>; const A: char = 'S'; fn g() -> R<A> { R } fn f() { «g()»; }",
            "R<'S'>",
        ),
        (
            "struct R<const N: i8>; fn g() -> R<{ -(3 + 4) }> { R } fn f() { «g()»; }",
            "R<-7>",
        ),
        (
            "struct R<const B: bool>; fn g() -> R<{ 1 < 2 && 3 != 3 }> { R } fn f() { «g()»; }",
            "R<false>",
        ),
        ("fn f(x: *const u8) { let y = x as *const [u8; «4»]; }", "usize"),
        // Each clause needs the associated type of the next one.
        (
            "trait L<S> { type O; fn l(&self, s: S) -> Self::O; } impl<S, A, B, C, D, E> L<S> for (A, B, C, D, E) where A: L<B::O>, B: L<C::O>, C: L<D::O>, D: L<E::O>, E: L<S> { type O = A::O; fn l(&self, s: S) -> A::O { loop {} } } struct I; impl<S> L<S> for I { type O = S; fn l(&self, s: S) -> S { s } } fn f(a: (I, I, I, I, I)) { «a.l(1u8)»; }",
            "u8",
        ),
        // The method decides the type of the parameter before the argument does.
        (
            "trait Same<R: ?Sized = Self> { fn same<'a>(&self, r: &'a R) -> &'a R; } impl<T> Same for [T] { fn same<'a>(&self, r: &'a Self) -> &'a Self { r } } fn f(a: &[u8], b: &[u8; 2]) { «a.same(b)»; }",
            "&[u8]",
        ),
    ];
    for (source, expected) in cases {
        let found = shown(Edition::E2024, source);
        assert_eq!(found.as_deref().unwrap_or_default(), expected, "{source}");
    }
    // Before the edition 2021, `into_iter` on an array gives references.
    let array = "fn f(a: [u8; 2]) { «a.into_iter().next()»; }";
    let found = [Edition::E2018, Edition::E2021].map(|edition| shown(edition, array));
    assert_eq!(found, [Some("Option<&u8>".to_owned()), Some("Option<u8>".to_owned())]);
    // Before the edition 2018, the library is an item of the root.
    for (source, expected) in [
        (
            "mod m { use std; fn f(a: &mut Vec<u8>) { «std::mem::take(a)»; } }",
            "Vec<u8>",
        ),
        (
            "#![no_std] mod m { use core; fn f(a: &mut u8) { «core::mem::take(a)»; } }",
            "u8",
        ),
    ] {
        assert_eq!(shown(Edition::E2015, source).as_deref(), Some(expected), "{source}");
    }
}

/// Contract: the length of an array is the value that rustc computes, or the array has no type. Defect: a rule takes two
/// arrays of different lengths for one type, or it misses each array with a named length.
#[test]
fn lengths() {
    let traits = "trait N { const X: usize = 1; } trait M { const X: usize; } struct S<T>(T);";
    let nested = "1 + {".repeat(12) + "0" + &"}".repeat(12);
    let cases = [
        ("struct S; impl S { const N: usize = 3; }", "S::N", "3"),
        (
            "mod m { pub struct S; impl S { pub const N: usize = 3; } }",
            "m::S::N",
            "3",
        ),
        (
            &format!("{traits} impl M for u16 {{ const X: usize = 2; }}"),
            "<u16 as M>::X",
            "2",
        ),
        (
            &format!("{traits} impl M for u16 {{ const X: usize = 2; }} impl N for u16 {{}}"),
            "<u16 as N>::X",
            "1",
        ),
        (
            &format!("{traits} impl M for S<u8> {{ const X: usize = 4; }} impl M for S<u16> {{ const X: usize = 5; }}"),
            "<S<u16> as M>::X",
            "5",
        ),
        (
            "trait N { const X: usize; } impl<T> N for Vec<T> { const X: usize = 6; } impl N for u8 { const X: usize = <Vec<u8>>::X + 1; }",
            "u8::X",
            "7",
        ),
        (
            "trait N { const X: usize; } impl N for u8 { const X: usize = 6; } impl u8 { const X: usize = 7; }",
            "u8::X",
            "7",
        ),
        ("enum E { A, B, C = 7, D, F }", "E::F as usize", "9"),
        ("enum E { A, B, C = 7, D, F }", "E::B as usize", "1"),
        (
            "const P: usize = 4;",
            "8 * (P < 8) as usize - P * (P == 8) as usize",
            "8",
        ),
        ("", "200u16 as u8 as usize", "200"),
        // 300 - 256.
        ("", "300u16 as u8 as usize", "44"),
        ("", "-1_i8 as u8 as usize", "255"),
        ("", "u8::MAX.ilog10() as usize + 1", "3"),
        (
            "const fn g(a: u32) -> usize { let b = a.div_ceil(8); if b > 2 { b as usize } else { 1 } }",
            "g(20) + g(16)",
            "4",
        ),
        (
            "const fn g<const N: u32>() -> usize { (N / 7 + 1) as usize }",
            "g::<32>()",
            "5",
        ),
        ("", &nested, "12"),
        // The compiler gives an error.
        ("const A: usize = B + B; const B: usize = A + A;", "A", ""),
        ("use std::mem;", "size_of::<char>() * mem::size_of::<usize>()", "16"),
        ("const fn size_of<T>() -> usize { 1 }", "size_of::<char>()", "1"),
    ];
    for (items, length, expected) in cases {
        let found = shown(Edition::E2024, &format!("{items} fn f(a: [u8; {length}]) {{ «a»; }}"));
        let expected = (!expected.is_empty()).then(|| format!("[u8; {expected}]"));
        assert_eq!(found, expected, "{items} {length}");
    }
}

/// Contract: an iterator shows its item, and a trait of the crate with the name `Iterator` gives none. Defect: a rule on
/// an iterator reports another chain, or it misses one.
#[test]
fn iterators() {
    let byte = || std("u8", &[]);
    let shared = |ty| Ty::Ref(false, Box::new(ty));
    let map = "use std::collections::HashMap; fn f(a: HashMap<u8, bool>) { ";
    let cases = [
        ("fn f(a: Vec<u8>) { «a.into_iter()»; }", Some(byte())),
        ("fn f(a: &Vec<u8>) { «a.into_iter()»; }", Some(shared(byte()))),
        ("fn f(a: [u8; 2]) { «a.into_iter()»; }", Some(byte())),
        (
            &format!("{map} «a.into_iter()»; }}"),
            Some(Ty::Tuple(vec![byte(), std("bool", &[])])),
        ),
        (
            &format!("{map} «(&a).into_iter()»; }}"),
            Some(Ty::Tuple(vec![shared(byte()), shared(std("bool", &[]))])),
        ),
        (&format!("{map} «a.into_values()»; }}"), Some(std("bool", &[]))),
        ("fn f(a: &[u8]) { «a.iter().rev().skip(1)»; }", Some(shared(byte()))),
        (
            "use std::{iter::Peekable, str::Chars}; struct S<'a>(Peekable<Chars<'a>>); fn f(a: S<'_>) { «a.0»; }",
            Some(std("char", &[])),
        ),
        ("fn f(a: impl Iterator<Item = u8>) { «a»; }", Some(byte())),
        ("fn f(a: u8) { «0..a»; }", Some(byte())),
        (
            "fn f(a: &[dependency::Value]) { «a.iter()»; }",
            Some(shared(Ty::Unknown)),
        ),
        ("trait Iterator {} fn f(a: impl Iterator) { «a»; }", None),
        ("fn f(a: Vec<u8>) { «a»; }", None),
    ];
    for (source, expected) in cases {
        let found = ask(source, |_, typed, n| typed.ty(n)?.items().cloned());
        assert_eq!(found, expected, "{source}");
    }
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
        ("fn f() { let a = 1; let b = (a); «b»; }", "1"),
        ("fn f() { let a: u8 = 1; «a»; }", "a"),
        ("fn f(a: u8) { «a»; }", "a"),
    ];
    for (source, expected) in origins {
        let found = ask(source, |_, typed, n| typed.origin(n).map(|n| n.text().to_vec()));
        assert_eq!(found.as_deref(), Some(expected.as_bytes()), "{source}");
    }
    let owners = [
        ("fn f() { «String::as_str»; }", std("String", &[])),
        ("use std::*; fn f() { «str::len»; }", std("str", &[])),
        // One of the two crates gives the name. The module and the type have two functions, and constants of one type.
        (
            "mod m { pub use std::*; pub use used::*; } use m::str; fn f() { «str::from_utf8»; }",
            Ty::Unknown,
        ),
        (
            "mod m { pub use std::*; pub use used::*; } use m::i32; fn f() { «i32::MAX»; }",
            std("i32", &[]),
        ),
    ];
    for (source, expected) in owners {
        let found = ask(source, |_, typed, n| typed.qualifier(n));
        assert_eq!(found, expected, "{source}");
    }
    // The items of the module `std::str` come before those of the type. A module can give the names of another crate.
    let selected = [
        ("use std::*; fn f() { «str::from_utf8»; }", "str::from_utf8"),
        (
            "mod m { pub use std::*; } fn f() { «m::mem::take::<u8>»; }",
            "mem::take",
        ),
        (
            "mod m { mod n { pub use std::*; } pub use self::n::{mem::take, str}; } use m::*; fn f() { «str::from_utf8»; }",
            "str::from_utf8",
        ),
        (
            "mod m { mod n { pub use std::*; } pub use self::n::{mem::take, str}; } use m::*; fn f() { «take::<u8>»; }",
            "mem::take",
        ),
    ];
    for (source, path) in selected {
        assert!(ask(source, |_, typed, n| typed.selects(n, path)), "{source}");
    }
}

/// An edit that moves an expression into a closure loses an adjustment of the compiler. The compiler borrows a reference
/// again at each place that states one, and it makes a new value of a type with `dyn`.
#[test]
fn coercions() {
    let cases = [
        ("fn g(a: &[u8]) {} fn f(a: &[u8; 2]) { g(«a»); }", Some(true)),
        ("fn g(a: &[u8]) {} fn f(a: &[u8]) { g(«a»); }", Some(true)),
        ("fn g(a: Vec<u8>) {} fn f(a: Vec<u8>) { g(«a»); }", Some(false)),
        ("fn g(a: &str) {} fn f(a: &String) { g(«a»); }", Some(true)),
        ("fn g<T>(a: T) {} fn f(a: String) { g(«a»); }", Some(false)),
        ("fn f(a: Box<dyn Send>) -> Box<dyn Send> { «a» }", Some(true)),
        ("fn f(a: &u8) { dependency::call(«a»); }", None),
        (
            "fn f(a: &'static [u8; 2]) -> Option<&'static [u8]> { «Some(a)» }",
            Some(true),
        ),
        (
            "fn f(a: &[u8; 2]) -> &[u8] { #[cfg(all())] { «a» } #[cfg(any())] { a } }",
            Some(true),
        ),
        ("fn f(a: Box<u8>) -> Box<dyn Send> { («a») }", Some(true)),
        ("fn f(a: Box<u8>) { «a» as Box<dyn Send>; }", Some(true)),
        // A cast needs a function pointer. An unknown function can ask for one.
        ("fn g() {} fn f() -> usize { «g» as usize }", Some(true)),
        ("fn g() {} fn f() { dependency::call(Some(«g»)); }", None),
        ("fn f(a: &[u8; 2]) -> *const u8 { «a» as *const u8 }", Some(true)),
        // An index that becomes a `usize` later uses no trait.
        (
            "fn f(a: [u8; 2]) { |mut i| { u8::max(«a»[i], 0); i = 1usize; }; }",
            Some(false),
        ),
        // An assertion compares references that it makes.
        (
            "fn f(a: *const u8, b: *mut u8) { assert_eq!(a, «b.cast::<u8>()»); }",
            Some(false),
        ),
        // The last field decides whether a struct can lose its size.
        (
            "trait A { type X: ?Sized; } impl A for u8 { type X = [u8; 2]; } impl A for u16 { type X = [u8]; } struct S<T: A> { x: T::X } fn f(a: &S<u8>) -> &S<u16> { «a» }",
            Some(true),
        ),
        // A supertrait gives a `dyn` type the value of its associated type.
        (
            "trait A: Iterator<Item = u8> {} fn f(a: Vec<&'static dyn A>) -> Vec<&'static dyn A<Item = u8>> { «a» }",
            Some(false),
        ),
        // An unknown method, field or operator can borrow the value.
        ("fn f(a: String) { «a».call(); }", None),
        (
            "struct S; impl std::ops::Deref for S { type Target = dependency::V; fn deref(&self) -> &dependency::V { loop {} } } fn f(a: S) { «a».x; }",
            None,
        ),
        (
            "struct S; impl PartialEq<S> for u8 { fn eq(&self, _: &S) -> bool { true } } fn f(a: u8) { «a» == dependency::V; }",
            None,
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(ask(source, |_, typed, n| typed.coerces(n)), expected, "{source}");
    }
    // The references that the compiler removes. A raw pointer keeps the one that it points at.
    let removed = [
        ("fn g(a: &u8) {} fn f(a: &u8) { g(«&a»); }", Some((2, false))),
        (
            "fn g(a: &mut u8) {} fn f(mut a: &mut u8) { g(«&mut a»); }",
            Some((2, true)),
        ),
        ("fn f(mut a: &mut u8) { let b = «&mut a» as *mut _; }", Some((1, false))),
        ("fn g(a: u8) {} fn f(a: u8) { g(«a»); }", None),
        // An unknown method can borrow the place as mutable.
        ("fn f(a: &mut Vec<u8>) { «a»[0].call(); }", None),
        // A `ref mut` binding borrows the place as mutable.
        (
            "fn f(a: &mut Vec<Option<u8>>) { if let Some(ref mut b) = «a»[0] {} }",
            Some((1, true)),
        ),
        (
            "fn f(a: &mut Vec<Option<u8>>) { match «a»[0] { Some(ref mut b) => {} None => {} } }",
            Some((1, true)),
        ),
        // A coercion borrows a mutable reference again, also behind an index.
        (
            "fn g(a: &mut u8) {} fn f(a: &mut Vec<&mut u8>) { g(«a»[0]); }",
            Some((1, true)),
        ),
        // An unknown part inside a type does not change the number. Two unknown types can differ.
        (
            "fn g(a: &[dependency::V]) {} fn f(a: &[dependency::V]) { g(«&a»); }",
            Some((2, false)),
        ),
        (
            "fn g(a: &u8) {} fn f(a: &mut dependency::V) { g(«&a»); }",
            Some((2, false)),
        ),
        ("fn g(a: &dependency::V) {} fn f(a: &dependency::V) { g(«&a»); }", None),
    ];
    for (source, expected) in removed {
        assert_eq!(ask(source, |_, typed, n| typed.dereferences(n)), expected, "{source}");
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

/// A saved definition must give the same bound as its source. Losing the packing limit either
/// warned on a 125-byte error or hid the warning on an ordinary 128-byte error.
#[test]
fn recorded_alignment() {
    let layout = |types: &Types<'_>, typed: &Typed<'_>, n: SyntaxNode<'_>| {
        let size = types.size(&typed.ty(n)?, 8);
        Some((size.bytes, size.align))
    };
    let item = "pub struct Error(u32, [u8; 121]);";
    for (repr, size) in [
        ("#[repr(C, packed)]", (125, 1)),
        ("#[repr(C)]", (128, 4)),
        ("#[repr(C, packed(2))]", (126, 2)),
        ("#[cfg_attr(all(), repr(packed))]", (125, 1)),
        ("#[cfg_attr(any(), repr(packed))]", (128, 4)),
        ("#[cfg_attr(all(), cfg_attr(all(), repr(packed)))]", (125, 1)),
        ("#[cfg_attr(all(), cfg_attr(any(), repr(packed)))]", (128, 4)),
        ("#[doc = \"packed\"]", (128, 4)),
    ] {
        let local = format!("{repr} {item} fn f(e: Error) {{ «e»; }}");
        assert_eq!(ask(&local, layout), Some(size), "{repr}");
        let store = store_of(&[("dependency", &format!("{repr} {item}"))]);
        let code = "fn f(e: dependency::Error) { «e»; }";
        assert_eq!(ask_with(store, Edition::E2024, code, layout), Some(size), "{repr}");
    }
}

/// A local item in the block that becomes a function body used to hide every call in that block.
#[test]
fn expanded_body() {
    let make = "macro_rules! make { ($body:block) => { fn f() -> u8 $body }; }";
    let code = "make!({ const X: i8 = -1; use core::mem::transmute as cast; unsafe { «cast(X)» } });";
    ask(&format!("{make} {code}"), |_, typed, call| {
        let mut parts = call.child_nodes();
        let path = parts.next().expect("a path");
        let arg = parts.next().expect("an argument");
        assert!(typed.selects(path, "mem::transmute"));
        assert_eq!(typed.placed(arg), Some(std("i8", &[])));
        assert_eq!(typed.ty(call), Some(std("u8", &[])));
    });
}

/// A type parameter hides an outer module, but a nearer import wins. Lookup and call selection used to disagree.
#[test]
fn parameter_scope() {
    let outer = "use std::process; trait Exit { fn exit(n: i32); }";
    for (body, standard) in [
        ("trait Run<process: Exit> { fn f() { «process::exit»(0) } }", false),
        ("fn f<process: Exit>() { use std::process; «process::exit»(0) }", true),
        ("fn f<process: Exit>() { fn process() {} «process::exit»(0) }", false),
        ("fn f<other: Exit>() { «process::exit»(0) }", true),
        // An outer block import used to hide the parameter of a nested function.
        (
            "fn g() { use std::process; fn f<process: Exit>() { «process::exit»(0) } }",
            false,
        ),
        (
            "fn g() { use std::process; fn f<process: Exit>() { use std::process; «process::exit»(0) } }",
            true,
        ),
    ] {
        let answer = ask(&format!("{outer} {body}"), |_, typed, path| {
            let named = typed.named(path.range().start, &["process", "exit"], true);
            (named, typed.selects(path, "process::exit"))
        });
        let item = standard.then(|| Named::Foreign("std::process::exit".into()));
        assert_eq!(answer, (item, standard), "{body}");
    }
}

/// Only a const parameter hides a bare value. A type parameter used to hide the call, and a comment hid the parameter.
#[test]
fn parameter_namespace() {
    let import = "use std::process::id;";
    for (body, constant) in [
        ("fn f<id>() -> u32 { «id»() }", false),
        (
            "fn g() { use std::process::id; fn f<const id: u32>() -> u32 { «id» } }",
            true,
        ),
        ("trait Run<const /* unit */ id: u32> { fn f() -> u32 { «id» } }", true),
    ] {
        let answer = ask(&format!("{import} {body}"), |_, typed, path| {
            let named = typed.named(path.range().start, &["id"], true);
            (named, typed.selects(path, "process::id"), typed.parameter(path))
        });
        let item = (!constant).then(|| Named::Foreign("std::process::id".into()));
        assert_eq!(answer, (item, !constant, constant), "{body}");
    }
}

/// A renamed primitive is still a primitive. Treating the import as a type alias hid redundant casts.
#[test]
fn primitive_imports() {
    for (item, alias) in [
        ("use std::primitive::u32 as Count;", false),
        ("use core::primitive::u32 as Count;", false),
        ("type Count = u32;", true),
        ("use std::os::raw::c_uint as Count;", true),
        ("use dependency::primitive::u32 as Count;", true),
    ] {
        for binding in ["let x = count();", "let x: Count = 0;"] {
            let code = format!("{item} fn count() -> Count {{ 0 }} fn f() {{ {binding} «x» as u32; }}");
            assert_eq!(ask(&code, |_, typed, n| typed.aliased(n)), alias, "{code}");
        }
    }
}

/// A closure input must state the reference type. The call itself used to justify an automatic dereference.
#[test]
fn closure_inputs() {
    for (params, stable) in [("|_: &str|", true), ("|_|", false), ("|_: &_|", false)] {
        let code = format!("fn f(s: String) {{ let read = {params} (); read(«&*s»); }}");
        let answer = ask(&code, |_, typed, n| typed.expected(n).map(|e| e.deref_stable()));
        assert_eq!(answer, Some(stable), "{code}");
    }
}

/// An ordinary impl satisfies a conditional const bound only outside const evaluation. Removing a borrow broke the call.
#[test]
fn const_arguments() {
    let items = "const trait Show {} const impl Show for &u32 {} impl Show for u32 {}";
    let conditional = "<T: [const] Show>(x: T)";
    for (params, body, takes) in [
        (conditional, "fn f() { take(«&0u32»); }", true),
        (conditional, "const fn f() { take(«&0u32»); }", false),
        (conditional, "const X: () = take(«&0u32»);", false),
        (conditional, "static X: () = take(«&0u32»);", false),
        (conditional, "fn f() { const { take(«&0u32»); } }", false),
        (conditional, "const fn f() { let g = || take(«&0u32»); }", true),
        (conditional, "fn f() { let _ = || const { take(«&0u32»); }; }", false),
        (conditional, "fn f() { let _ = [(); { take(«&0u32»); 0 }]; }", false),
        (conditional, "fn f() { let _ = [take(«&0u32»); 2]; }", true),
        ("<T>(x: T) where T: [const] Show", "const X: () = take(«&0u32»);", false),
        ("<T: Show>(x: T)", "const fn f() { take(«&0u32»); }", true),
        (
            "<T: Show, const N: usize>(x: T)",
            "const X: () = take::<_, 0>(«&0u32»);",
            true,
        ),
    ] {
        let code = format!("{items} const fn take{params} {{ std::mem::forget(x); }} {body}");
        assert_eq!(
            ask(&code, |_, typed, n| typed.takes(n, &std("u32", &[]))),
            takes,
            "{code}"
        );
    }
}

/// Contract: a type implements the traits that the library and the crate state for it. A trait of the crate with the name
/// of a standard trait is another trait. Defect: an edit does not compile, or it changes the behavior.
#[test]
fn traits() {
    let holds = [
        (
            "fn f(a: impl Iterator<Item = u8>) { «a»; }",
            "iter::Iterator",
            Some(true),
        ),
        (
            "fn f<T: ExactSizeIterator>(a: T) { «a»; }",
            "iter::Iterator",
            Some(true),
        ),
        (
            "fn f<T>(a: T) where T: std::io::Read + Send { «a»; }",
            "io::Read",
            Some(true),
        ),
        ("fn f(a: Box<dyn std::io::Write>) { «a»; }", "io::Write", Some(true)),
        (
            "trait Iterator {} fn f(a: impl Iterator) { «a»; }",
            "iter::Iterator",
            Some(false),
        ),
        ("fn f(a: Vec<u8>) { «a»; }", "iter::Iterator", Some(false)),
        ("fn f<T>(a: T) { «a»; }", "clone::Clone", Some(false)),
        ("fn f(a: dependency::Value) { «a»; }", "clone::Clone", None),
        (
            "#[derive(dependency::Copy)] struct S; fn f(a: S) { «a»; }",
            "clone::Clone",
            None,
        ),
        (
            "#[dependency::derive] struct S; fn f(a: S) { «a»; }",
            "clone::Clone",
            None,
        ),
        // This macro boxes each future, so nothing in it is pinned.
        (
            "#[dependency::async_trait] trait T { async fn g(&self); } fn f(a: &impl T) { «a.g()»; }",
            "marker::Unpin",
            Some(true),
        ),
        (
            "#[derive(Clone, Copy)] struct S<T: ?Sized>(T); fn f(a: S<String>) { «a»; }",
            "marker::Copy",
            Some(false),
        ),
        (
            "#[derive(Clone, Copy)] struct S<const N: usize, T>([T; N]); fn f(a: S<2, u8>) { «a»; }",
            "marker::Copy",
            Some(true),
        ),
        // A derive adds `T::X: Copy` here.
        (
            "trait X { type X; } #[derive(Clone, Copy)] struct S<T: X>(T::X); fn f<T: X + Copy>(a: S<T>) { «a»; }",
            "marker::Copy",
            Some(false),
        ),
        (
            "trait X { type X; } #[derive(Clone, Copy)] struct S<T: X>(T::X); fn f<T: X<X = u8> + Copy>(a: S<T>) { «a»; }",
            "marker::Copy",
            Some(true),
        ),
        // The derive of an enum names the variant of its default. A packed type and a union copy their fields.
        (
            "#[derive(Default)] enum E<T> { #[default] A, B(T) } struct N; fn f(a: E<N>) { «a»; }",
            "default::Default",
            Some(true),
        ),
        (
            "#[derive(Clone)] #[repr(packed)] struct S<T>(T); fn f(a: S<String>) { «a»; }",
            "clone::Clone",
            Some(false),
        ),
        (
            "#[derive(Clone, Copy)] union U<T> { a: std::mem::ManuallyDrop<T> } fn f(a: U<String>) { «a»; }",
            "clone::Clone",
            Some(false),
        ),
        // The library states that `&Box<[T]>` is no iterator. This says nothing about another type.
        ("fn f(a: &Box<[u8]>) { «a»; }", "iter::Iterator", Some(false)),
        ("fn f(a: &dependency::Value) { «a»; }", "iter::Iterator", None),
        ("fn f(a: &mut dependency::Value) { «a»; }", "clone::Clone", Some(false)),
    ];
    for (source, path, expected) in holds {
        let found = ask(source, |_, typed, n| typed.holds(&typed.ty(n)?, path));
        assert_eq!(found, expected, "{source}");
    }
    // A rule reads the implementations that the crate writes or derives.
    let own = [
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
    for (source, expected) in own {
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

/// Contract: a macro can put one argument into two arms, where its type, the function that it selects or the arguments of
/// that function differ. What differs is not known. Defect: a rule reads the first arm, and its edit is wrong in the other
/// one.
#[test]
fn copies() {
    let each = "macro_rules! each { ($a:expr, $i:ident => $e:expr) => { match $a { Ok($i) => $e, Err($i) => $e } }; } ";
    let cases = [
        (
            "Result<u8, u8>",
            "«i.into()»",
            Some("u64"),
            Some(vec![std("u8", &[]), std("u64", &[])]),
        ),
        ("Result<u8, u16>", "«i.into()»", Some("u64"), Some(Vec::new())),
        ("Result<String, Vec<u8>>", "«i.len()»", Some("usize"), None),
        (
            "Result<u8, u16>",
            "drop::<u64>(«i.clone()».into())",
            None,
            Some(Vec::new()),
        ),
    ];
    for (of, value, ty, expected) in cases {
        let result = ty.unwrap_or("()");
        let source = format!("{each}fn f(a: {of}) -> {result} {{ each!(a, i => {value}) }}");
        let (shown, selected) = ask(&source, |_, typed, n| {
            let functions = ["convert::Into::into", "string::String::len", "clone::Clone::clone"];
            let selected = functions.iter().find_map(|path| typed.selected(n, path));
            assert_eq!(typed.dereferences(n), None, "{source}");
            (typed.ty(n).and_then(|t| typed.display(&t)), selected)
        });
        assert_eq!((shown.as_deref(), selected), (ty, expected), "{source}");
    }
}

/// Contract: the type of a call follows from its own parts, as the pinned `expr_type_is_certain` reads it, unless its
/// path leaves a generic parameter open. rustc counts a lifetime as one when a `where` clause or the bound of a type names
/// it. Defect: the edit of `unit_arg` leaves out the type that the code needs.
#[test]
fn certainty() {
    let cases = [
        ("fn g<'a>(a: &'a u8) {} fn f() { «g(&1)»; }", true),
        ("fn g<'a>(a: &'a u8) where 'a: 'static {} fn f() { «g(&1)»; }", false),
        ("fn g<'a: 'static>(a: &'a u8) {} fn f() { «g(&1)»; }", false),
        // An associated type does not decide a lifetime.
        (
            "trait T { type N<'a>; } impl T for u8 { type N<'a> = &'a u8; } fn g<'a>(a: <u8 as T>::N<'a>) -> &'a u8 { a } fn f() { «g(&1)»; }",
            false,
        ),
        ("fn g(a: impl Into<u8>) {} fn f() { «g(1_u8)»; }", true),
        ("fn g<'a>(a: impl Into<&'a u8>) {} fn f() { «g(&1)»; }", false),
        ("fn g<T>() {} fn f() { «g::<u8>()»; }", true),
        ("fn g<T>() {} fn f() { «g::<_>()»; }", false),
        // The type of a local can leave out a lifetime, but no type.
        ("struct S<'a>(&'a u8); fn f(a: S) { «a»; }", true),
        ("struct S<T = u8>(T); fn f(a: S) { «a»; }", false),
        ("struct S<T>(T); type A = S<u8>; fn f(a: A) { «a»; }", true),
        ("struct S<T>(T); type A<T = u8> = S<T>; fn f(a: A) { «a»; }", false),
    ];
    for (source, expected) in cases {
        assert_eq!(ask(source, |_, typed, n| typed.certain(n)), expected, "{source}");
    }
}

/// Contract: a constant expression has the value that the pinned Clippy computes. It computes none for `-128_i8`, for
/// a `static` or for an overflow. The type drops the bits that a shift moves out. A constant whose value only the
/// compiler knows is opaque. Defect: a rule reports a comparison that has two results, or it misses a cast of a
/// `static`.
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
    let opaque = [
        ("const N: u8 = g(); const fn g() -> u8 { 4 } fn f() { «N + 1»; }", true),
        ("const N: u8 = 4; fn f() { «N + 1»; }", false),
        ("static N: u8 = 4; fn f() { «N + 1»; }", false),
    ];
    for (source, expected) in opaque {
        assert_eq!(ask(source, |_, typed, n| typed.opaque(n)), expected, "{source}");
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

/// Contract: a number has the name of its type. Defect: a rule reads a type of the crate as a number.
#[test]
fn numbers() {
    let cases = [
        ("fn f(a: u8) { «a + 1»; }", Some("u8")),
        ("fn f(a: &u8) { «1 & *a»; }", Some("u8")),
        ("fn f(a: &&f32) { «a»; }", Some("f32")),
        ("fn f() { «1 + 2»; }", Some("i32")),
        ("fn f() { let a = 1.5; «-a»; }", Some("f64")),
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
    let local = Ty::Local(0, 0, Vec::new());
    let cases = [
        (byte.clone(), "ops::Add", shared(byte.clone()), Some(true)),
        (byte.clone(), "ops::Add", wide.clone(), Some(false)),
        (byte.clone(), "ops::Shl", wide.clone(), Some(true)),
        (byte.clone(), "cmp::PartialEq", shared(byte.clone()), Some(false)),
        (std("String", &[]), "cmp::PartialEq", shared(text.clone()), Some(true)),
        (std("String", &[]), "ops::AddAssign", shared(text), Some(true)),
        (vector("u8"), "cmp::PartialEq", vector("u8"), Some(true)),
        (vector("u8"), "cmp::PartialEq", byte.clone(), Some(false)),
        (local.clone(), "ops::Add", byte.clone(), Some(true)),
        (local.clone(), "ops::Add", wide, Some(false)),
        (local.clone(), "cmp::PartialEq", local, Some(true)),
        (Ty::Unknown, "ops::Add", byte, None),
    ];
    for (a, path, b, expected) in cases {
        let found = ask(own, |_, typed, _| typed.operates(&a, path, &b));
        assert_eq!(found, expected, "{a:?} {path} {b:?}");
    }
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
    let (byte, wide, local) = (std("u8", &[]), std("u16", &[]), Ty::Local(0, 0, Vec::new()));
    let cases = [
        (&byte, &wide, true),
        (&wide, &byte, false),
        (&byte, &local, true),
        (&wide, &local, false),
    ];
    for (from, to, expected) in cases {
        let found = ask(own, |_, typed, _| typed.converts(from, to));
        assert_eq!(found, expected, "{from:?} {to:?}");
    }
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

/// Contract: another crate finds the public definitions of a crate in its record, with their types. Defect: a rule
/// misses code that uses a dependency, or it reports correct code.
#[test]
fn records() {
    let store = check_record::used(&check_record::record().types).expect("a complete record");
    for (marked, expected) in [
        ("fn f(a: used::Point) { «a.parts»; }", "[f64; 2]"),
        ("fn f(a: used::Point<u8, 3>) { «a.map(|p| p > 1)»; }", "Point<bool, 3>"),
        ("fn f(a: used::Point<u8, 3>) { for p in a { «p»; } }", "u8"),
        ("fn f(a: used::Row<u8>) { «a[0].first()»; }", "Option<&u8>"),
        ("fn f() { «used::Point::<u8, 3>::SIZE»; }", "usize"),
        // The method is private.
        ("fn f(a: used::Point) { «a.name()»; }", ""),
        ("use used::*; fn f(a: &Shape) { «a.both()»; }", "(u64, u8)"),
        (
            "use used::*; struct S; impl Area for S { type Unit = i32; fn area(&self) -> i32 { 1 } } fn f(a: S) { «a.each().next()»; }",
            "Option<i32>",
        ),
        (
            "fn f() { for s in used::all() { if let used::Shape::Text { text } = s { «text»; } } }",
            "String",
        ),
        ("fn f(a: used::Bits) { unsafe { «a.real» }; }", "f32"),
        ("fn f() { «used::COUNT.0»; }", "u16"),
        ("fn f(a: used::Table<u8, bool>) { «a.get(&1)»; }", "Option<&bool>"),
        (
            "use used::Area; unsafe fn g(a: *const u8) -> ! { loop {} } fn f() { «used::boxed(&mut |a| a > 1, g).area()»; }",
            "i8",
        ),
        ("async fn f() { «used::later(async { Some(1u8) }).await»; }", "Vec<u8>"),
        // The import `alloc` is a function, so the first name of the other import is still the crate.
        (
            "extern crate alloc; mod m { use alloc::alloc::{alloc, Layout}; fn f(a: Layout) { «a.size()»; } }",
            "usize",
        ),
        // The function and the module are private.
        ("fn f() { «used::hidden()»; }", ""),
        ("fn f() { «used::shapes::all()»; }", ""),
    ] {
        let found = ask_with(store.clone(), Edition::E2024, marked, |_, typed, n| {
            typed.display(&typed.ty(n)?)
        });
        assert_eq!(found.unwrap_or_default(), expected, "{marked}");
    }
    // A glob import brings the trait of `use Trait as _` into scope.
    let prelude = "pub mod prelude { pub use crate::Loud as _; } pub trait Loud { fn loud(&self) -> u16; } \
                   impl Loud for u8 { fn loud(&self) -> u16 { 1 } }";
    let loud = "use used::prelude::*; fn f(a: u8) { «a.loud()»; }";
    // The import gives only a type, so the function `Err` of the prelude keeps its name.
    let error = "use used::Err; fn f() -> Result<u8, u16> { «Err(1)» }";
    for (record, marked, expected) in [(prelude, loud, "u16"), ("pub enum Err { A }", error, "Result<u8, u16>")] {
        let found = ask_with(store_of(&[("used", record)]), Edition::E2024, marked, |_, typed, n| {
            typed.display(&typed.ty(n)?)
        });
        assert_eq!(found.as_deref(), Some(expected), "{marked}");
    }
}

/// Contract: a crate of procedural macros has no item, so a glob import of its names hides no name of the prelude, and a
/// crate that uses it has a complete record. Defect: `Vec` and each bound `T: Clone` are unknown in a file with such an
/// import, or the record of each crate that uses `serde_derive` stops with a panic.
#[test]
fn crates_of_procedural_macros() {
    let used = "pub use dependency::*; pub fn g() -> Vec<u8> { Vec::new() }";
    let store = store_of(&[("dependency", ""), ("used", used)]);
    for marked in [
        "use dependency::*; fn f(a: Vec<u8>) { «a»; }",
        "fn f() { «used::g()»; }",
    ] {
        let found = ask_with(store.clone(), Edition::E2024, marked, |_, typed, n| {
            typed.display(&typed.ty(n)?)
        });
        assert_eq!(found.as_deref(), Some("Vec<u8>"), "{marked}");
    }
}

/// Contract: an attribute macro can remove its item, and a derive gives an impl with bounds that only the macro knows. A
/// name or an argument that depends on them has no type. Defect: a call has the type of an item that does not exist, or a
/// derived method has none.
#[test]
fn items_of_procedural_macros() {
    let traits = "pub trait Named { fn named(&self) -> u16; } pub trait Zero<T> { fn zero(&self) -> T; }";
    let store = store_of(&[("dependency", traits), ("used", "")]);
    for (marked, expected) in [
        (
            "mod a { #[used::gone] pub fn g() -> u8 { 1 } pub fn g() -> u16 { 2 } } fn f() { «a::g()»; }",
            "u16",
        ),
        (
            "mod a { #[used::one] pub fn g() -> u8 { 1 } #[used::two] pub fn g() -> u16 { 2 } } use a::g; fn f() { «g()»; }",
            "",
        ),
        (
            "use dependency::Named; #[derive(Named)] struct S<T>(T); struct N; fn f(s: S<N>) { «s.named()»; }",
            "u16",
        ),
        (
            "use dependency::Zero; #[derive(Zero)] struct S; fn f(s: S) { «s.zero()»; }",
            "",
        ),
        // The derive and the struct have one name in two namespaces.
        (
            "mod m { pub struct Own(pub u8); } use m::*; use used::Own; fn f(a: Own) { «a.0»; }",
            "u8",
        ),
    ] {
        let found = ask_with(store.clone(), Edition::E2024, marked, |_, typed, n| {
            typed.display(&typed.ty(n)?)
        });
        assert_eq!(found.unwrap_or_default(), expected, "{marked}");
    }
}

/// Contract: a call of a macro of another crate has the type of its output, and its `$crate` is the crate that defines it.
/// Defect: `anyhow!(..)`, `info!(..)` and each item of `pin_project!` have no type, or they have that of another item.
#[test]
#[expect(clippy::literal_string_with_formatting_args, reason = "a source has a format string")]
fn macros_of_other_crates() {
    let inner = "
        pub struct Deep(pub u16);
        #[macro_export] macro_rules! deep { ($v:expr) => { $crate::Deep($v) } }
        #[doc(hidden)] #[macro_export] macro_rules! __both { ($v:expr) => { ($crate::Deep($v), $v) } }
    ";
    let used = r#"
        pub struct Error;
        impl Error { pub fn new(text: std::fmt::Arguments<'_>) -> Self { Self } }
        #[doc(hidden)] pub mod __private { pub use std::{format, format_args}; pub use inner::__both; }
        pub mod prelude { pub use crate::error; pub use inner::*; }
        #[macro_export]
        macro_rules! error {
            // One rule: any format string.
            ($($arg:tt)*) => { $crate::Error::new($crate::__private::format_args!($($arg)*)) };
        }
        #[macro_export] macro_rules! text { ($($arg:tt)*) => { $crate::__private::format!($($arg)*) } }
        #[macro_export] macro_rules! both { ($v:expr) => { $crate::__private::__both!($v) } }
        #[macro_export] macro_rules! item {
            (struct $name:ident { $($field:ident: $ty:ty),* }) => {
                struct $name { $($field: $ty),* }
                impl $name { fn made($($field: $ty),*) -> Self { Self { $($field),* } } }
            };
        }
        #[macro_export] macro_rules! own { ($v:expr) => {{ let x = 1u8; $v }} }
        #[macro_export(local_inner_macros)] macro_rules! outer { ($v:expr) => { __step!(!($v)) } }
        #[doc(hidden)] #[macro_export] macro_rules! __step { ($v:expr) => { Some($v) } }
        macro_rules! make { () => { #[macro_export] macro_rules! made { () => { $crate::Error } } } }
        make!();
        #[macro_export] macro_rules! used { () => { 1u8 } }
    "#;
    let large = "#[macro_export] macro_rules! large { () => { [VALUES] } }".replace("VALUES", &"1u8, ".repeat(2_000));
    let used = &format!("{used}{large}");
    let store = store_of(&[("inner", inner), ("used", used)]);
    for (marked, expected) in [
        ("fn f() { let v = «used::error!(\"a {}\", 1)»; }", "Error"),
        ("use used::error; fn f() { let v = «error!(\"a\")»; }", "Error"),
        ("use used::error as fail; fn f() { let v = «fail!(\"a\")»; }", "Error"),
        // The macro and the module have one name in two namespaces.
        (
            "mod error {} use used::error; fn f() { let v = «error!(\"a\")»; }",
            "Error",
        ),
        (
            "mod own { pub use used::error; } use own::*; fn f() { let v = «error!(\"a\")»; }",
            "Error",
        ),
        (
            "fn f() { let mut a = «Vec::new()»; used::own!(a.push(1u8)); }",
            "Vec<u8>",
        ),
        ("fn f() { let v = «used::text!(\"a {}\", 1)»; }", "String"),
        ("fn f() { let a = «1»; used::text!(\"{:a$}\", 1); }", "usize"),
        // The crate has no link to the crate of these macros.
        ("use used::prelude::*; fn f() { let v = «deep!(1)»; }", "Deep"),
        (
            "#[macro_use] extern crate used; fn f() { let v = «both!(1)»; }",
            "(Deep, i32)",
        ),
        (
            "used::item! { struct S { a: u8, b: bool } } fn f(s: S) { «s.b»; }",
            "bool",
        ),
        ("used::item! { struct S { a: u8 } } fn f() { «S::made(1)»; }", "S"),
        ("fn f(x: bool) { let v = «used::own!(x)»; }", "bool"),
        ("fn f(x: bool) { let v = «used::outer!(x)»; }", "Option<bool>"),
        ("fn f() { let v = «used::made!()»; }", "Error"),
        // A macro can have the name of its crate, as `anyhow!`.
        (
            "use used::used; fn f() { used!(); let v = «used::error!(\"a\")»; }",
            "Error",
        ),
        // The rules of the macro also bound the output, so a small crate can call it.
        ("fn f() { let v = «used::large!()»; }", "[u8; 2000]"),
        // A macro of the crate comes first.
        (
            "#[macro_use] extern crate used; macro_rules! error { () => { 1u8 } } fn f() { let v = «error!()»; }",
            "u8",
        ),
        ("use used::*; fn f() { let v = «missing!()»; }", ""),
    ] {
        let found = ask_with(store.clone(), Edition::E2024, marked, |_, typed, n| {
            typed.display(&typed.ty(n)?)
        });
        assert_eq!(found.unwrap_or_default(), expected, "{marked}");
    }
}

/// The compiler and the source writer must agree on v5. A change to field order or sorting invalidates stored records.
#[test]
fn record_bytes() {
    let (standard, _) = Store::standard().export(0).expect("the standard record");
    assert!(standard == include_bytes!("../src/std.types").as_slice());

    // The path table assigns numbers on first use. A missing place occupies a full pair.
    let store = store_of(&[("used", "pub struct A; pub struct B; pub struct C;")]);
    let (types, _) = store
        .export(store.known("crate used"))
        .expect("the root and three items");
    let spots = [Some(("a.rs", 0)), None, Some(("é.rs", 26)), Some(("a.rs", 11))];
    let record = Record::new(types, spots.into_iter());
    let words = [0x7273_6305_u32, 4, 0, 0, NO, NO, 1, 26, 0, 11];
    let mut places = words.map(u32::to_le_bytes).as_flattened().to_vec();
    places.extend_from_slice("a.rs\0é.rs".as_bytes());
    assert_eq!(record.places, places);
    let note = Places::read(record.places).expect("two files");
    assert_eq!(
        [0, 1, 2, 3].map(|row| note.find(row)),
        spots.map(|p| p.map(|(file, at)| (file, at as usize)))
    );
    assert_eq!(note.find(4), None);
    places[8] = 2;
    assert_eq!(Places::read(places.clone()).err(), Some(BadRecord::Table("places")));
    places[8] = 0;
    places.pop();
    places.push(0xff);
    assert_eq!(Places::read(places).err(), Some(BadRecord::Table("places")));
}

/// A comment can move a definition without changing its type. Reusing the type digest for navigation
/// would open the previous position after the edit or after undo.
#[test]
fn record_locations() {
    let make = |text| {
        check_record::with(text, &Store::standard(), |_, code| {
            typed::record("used", code, Store::standard()).expect("a public item")
        })
    };
    let before = make("pub struct A;");
    let after = make("// hi\npub struct A;");
    assert_eq!(before.types, after.types);
    let old = Places::read(before.places).expect("original places");
    let new = Places::read(after.places).expect("new places");
    for (places, at) in [(&old, 11), (&new, 17), (&old, 11)] {
        assert_eq!(places.find(1), Some(("lib.rs", at)));
    }
}

/// An external row must match its named record and arity. A shorter dependency can redirect a reexport
/// to the next record. Repeated loads must keep the result of both successful and failed links.
#[test]
fn external_rows() {
    let reexport = |store: &Store| {
        check_record::with("pub use inner::Part;", store, |_, code| {
            typed::record("used", code, store.clone()).expect("a reexport").types
        })
    };
    let mut original = store_of(&[("inner", "pub mod Part {}")]);
    let used = reexport(&original);
    let mut short = store_of(&[("inner", " "), ("next", " ")]);
    let mut reads = 0;
    let mut read = |_: &str| {
        reads += 1;
        Some(used.as_slice())
    };
    assert_eq!(short.load("used", &mut read), Err(BadRecord::Missing));
    assert_eq!(short.load("used", &mut read), Err(BadRecord::Missing));
    assert_eq!(Store::standard().load("inner", &mut read), Err(BadRecord::Missing));
    let first = original.count();
    for (name, root) in [("left", first), ("right", first + 1), ("left", first)] {
        assert_eq!(original.load(name, &mut read), Ok(root));
    }
    assert_eq!(reads, 4);

    let generic = reexport(&store_of(&[("inner", "pub struct Part<T>(pub T);")]));
    let mut plain = store_of(&[("inner", "pub struct Part;")]);
    assert_eq!(plain.load("used", &mut |_| Some(&generic)), Err(BadRecord::Missing));
}

/// Contract: a damaged record gives an error, or types without a panic. Defect: a file that a crash or a full disk
/// damaged stops the linter. The corpus holds changes that did this, and the fuzz target `record` looks for more.
#[test]
fn damaged_records() -> io::Result<()> {
    let record = &check_record::record().types;
    let read = &mut |name: &str| (name == "used").then_some(record.as_slice());
    assert_eq!(Store::default().load("used", read), Err(BadRecord::Missing));
    let mut damaged = record.clone();
    damaged[0] = 4;
    assert_eq!(Store::read(&damaged).err(), Some(BadRecord::Format));
    damaged[0] = 5;
    damaged.push(0);
    assert_eq!(Store::read(&damaged).err(), Some(BadRecord::Table("names")));
    damaged.truncate(record.len());
    damaged[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(Store::read(&damaged).err(), Some(BadRecord::Table("definitions")));
    for len in 0..record.len() {
        assert!(check_record::used(&record[..len]).is_err(), "{len} bytes");
    }
    for (place, word) in (0..).zip(record.as_chunks::<4>().0) {
        let next = u32::from_le_bytes(*word).wrapping_add(1);
        check_record::input([u32::to_le_bytes(place), next.to_le_bytes()].as_flattened());
    }
    for change in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus/record"))? {
        check_record::input(&fs::read(change?.path())?);
    }
    Ok(())
}
