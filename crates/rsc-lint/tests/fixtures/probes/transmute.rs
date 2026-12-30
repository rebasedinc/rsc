//! Check the adjusted argument and the result before coercion. A change of lifetime keeps the call.
#![warn(clippy::crosspointer_transmute, clippy::missing_transmute_annotations, clippy::transmute_int_to_bool)]
#![warn(clippy::transmute_int_to_non_zero, clippy::transmute_ptr_to_ptr, clippy::transmute_ptr_to_ref)]
#![warn(clippy::useless_transmute, clippy::wrong_transmute, clippy::transmute_bytes_to_str)]
#![allow(unused, unnecessary_transmutes)]
use std::{mem::transmute as convert, num::NonZero};
struct Word(usize);
struct Borrow<'a>(&'a str);
fn same(items: Vec<u8>) -> Vec<u8> { unsafe { convert(items) } }
unsafe fn lifetime<'a, 'b>(view: Borrow<'a>) -> Borrow<'b> { unsafe { convert(view) } }
unsafe fn hidden<'a>(view: &Borrow<'a>) -> *const Borrow<'a> { unsafe { convert(view) } }
fn pointer<T, U>(a: &T, b: &mut T) {
    unsafe {
        let _: *const T = convert(a);
        let _: *mut T = convert(a);
        let _: *const U = convert(b);
    }
}
unsafe fn address(p: *const Word, x: Word, y: usize, f: f64) {
    unsafe {
        let _: Word = convert(p);
        let _: *mut Word = convert(x);
        let _: *const Word = convert(y);
        let _: *mut u8 = convert(f);
    }
}
unsafe fn numbers(x: u8, y: i8) {
    unsafe {
        let _: bool = convert(x & 1);
        let _: bool = convert(y);
        let _: NonZero<u8> = convert(x);
        let _: NonZero<u8> = convert(y);
    }
}
unsafe fn pointers(p: *const u8, q: *mut u8) {
    unsafe {
        let _: *const u32 = convert(p);
        let _: *mut u8 = convert(p);
        let _: *const u16 = convert(q);
        let _: &u8 = convert(p);
        let _: &mut u16 = convert(q);
        let _ = convert::<*const u8, &u16>(p);
        let _ = convert::<_, &mut u16>(q);
    }
}
#[clippy::msrv = "1.37"]
unsafe fn old(p: *const u8) {
    unsafe {
        let _: *const u32 = convert(p);
        let _: *mut u8 = convert(p);
        let _ = convert::<*const u8, &u16>(p);
    }
}
fn local(x: u8) -> bool {
    fn convert(x: u8) -> bool { x != 0 }
    convert(x)
}
#[clippy::msrv = "1.19"]
unsafe fn bytes(x: &[u8], y: &mut [u8]) {
    let _: &str = unsafe { convert(x) };
    let _: &mut str = unsafe { convert(y) };
}
#[clippy::msrv = "1.83"]
const unsafe fn constant(x: &mut [u8]) -> &mut str { unsafe { convert(x) } }
unsafe fn text(x: &[u8]) -> &str { unsafe { convert(x) } }
unsafe fn other(x: &[u32]) -> &[f32] { unsafe { convert(x) } }
unsafe fn field(x: Outer, y: private::Hidden) {
    let _: *const u16 = unsafe { convert(x) };
    let _: *const u16 = unsafe { convert(y) };
}
struct Outer(*const u8);
mod private { pub struct Hidden(*const u8); }
#[repr(transparent)]
struct Foo(u128);
fn take(_: Foo) {}
fn annotations(n: u128) {
    use core::mem::transmute as t;
    unsafe {
        take(t(n));
        take(t::<>(n));
        take(t::<_, Foo>(n));
        take(t::<u128, Foo>(n));
        take(t::<_, /* units */ Foo>(n));
    }
    let _: Foo = unsafe { t(n) };
}
mod child {
    use super::Foo;
    use std::mem::transmute as t;
    fn take(_: Foo) {}
    pub fn f(n: u128) { unsafe { take(t(n)) } }
}
mod nested {
    use std::mem::transmute as t;
    #[repr(transparent)]
    struct Bar(u128);
    fn take(_: Bar) {}
    pub fn f(n: u128) { unsafe { take(t(n)) } }
}
fn local_type(n: u128) {
    #[repr(transparent)]
    struct Inner(u128);
    fn take(_: Inner) {}
    unsafe { take(convert(n)) }
}
fn pointer_abi(p: *mut ()) {
    fn rust(_: fn() -> bool) {}
    fn foreign(_: extern "C" fn() -> bool) {}
    unsafe { rust(convert(p)); foreign(convert(p)); }
}
// Only an inferred argument of the call counts. The inner element type can come from the array.
fn complete(n: [u8; 16]) { unsafe { take(convert::<[_; 16], Foo>(n)) } }
// A local value hides the import, even with the same argument and result types.
fn shadowed(n: u128) {
    let convert = Foo;
    take(convert(n));
}
// Check the names inside type arguments and tuples. An unimported module path gives E0433 in its own body.
#[repr(transparent)]
struct Holder<T>(T);
mod leaf {
    use super::{Holder, convert};
    #[repr(transparent)]
    struct Part(u128);
    fn generic(_: Holder<Part>) {}
    fn tuple(_: (Part,)) {}
    pub fn check(n: u128) {
        unsafe {
            generic(convert(n));
            tuple(convert(n));
        }
    }
}
mod imported {
    use super::{Holder, convert};
    use crate::imported;
    #[repr(transparent)]
    struct Part(u128);
    fn generic(_: Holder<Part>) {}
    fn tuple(_: (Part,)) {}
    pub fn check(n: u128) {
        unsafe {
            generic(convert(n));
            tuple(convert(n));
        }
    }
}
// A path inside an active macro argument can resolve even when its input type is unavailable.
macro_rules! choose {
    ($a:expr, $b:expr, $c:expr) => { $c };
}
fn selected() {
    const VALUE: u128 = 0;
    unsafe { choose!((), (), take(core::mem::transmute(VALUE))) }
}
// A primitive spelling can resolve to a local type. The unqualified annotation gives E0308.
mod shadow {
    use super::take;
    #[allow(non_camel_case_types)]
    struct u128;
    pub fn check(n: core::primitive::u128) { unsafe { take(core::mem::transmute(n)) } }
}
