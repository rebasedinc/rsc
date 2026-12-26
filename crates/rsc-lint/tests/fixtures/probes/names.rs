//! Name and declaration rules: the length of a name, the visibility and the result type decide the report.
#![warn(clippy::deprecated_cfg_attr, clippy::doc_suspicious_footnotes, clippy::empty_docs, clippy::enum_variant_names)]
#![warn(clippy::extra_unused_type_parameters, clippy::inherent_to_string, clippy::items_after_test_module)]
#![warn(clippy::len_without_is_empty, clippy::module_inception, clippy::needless_doctest_main)]
#![warn(clippy::redundant_field_names, clippy::redundant_static_lifetimes, clippy::self_named_constructors)]
#![warn(clippy::unused_unit, clippy::upper_case_acronyms)]
#![allow(unused)]
use std::{marker::PhantomData, ops::RangeFrom};
enum A1 { OneKind, TwoKind, ThreeKind }
enum A2 { OneKind, TwoKind }
enum A3 { FooA, FooB, FooC }
enum A4 { A4One, A4Two, Other }
pub enum A5 { OneKind, TwoKind, ThreeKind }
enum A6 { Kind, OneKind, TwoKind }
pub mod b1 { mod b1 {} pub mod b2 {} }
pub mod b2 { #[cfg(any())] mod b2 {} }
#[cfg(test)] mod tests { fn t() {} }
struct C1 { start: u8 }
fn c01(start: u8) -> C1 { C1 { start: start } }
fn c02(start: u8) -> RangeFrom<u8> { RangeFrom { start: start } }
fn c03(start: u8, end: u8) -> std::ops::Range<u8> { std::ops::Range { start: start, end: end } }
static D1: &'static str = "a";
static D2: &'static u8 = &16;
const D3: &'static [u8] = &[1];
const D4: fn(&'static u8) = |_| {};
trait D5 { const E: &'static str; }
pub struct E1;
impl E1 {
    fn to_string(&self) -> String { String::new() }
    pub fn e1(&self) -> Self { E1 }
}
pub struct E2(u8);
impl E2 { pub fn to_string(&self) -> String { String::new() } pub fn e2() -> Self { E2(1) } }
pub struct E3<T>(T);
impl<T> E3<T> { pub fn to_string<U>(&self) -> String { String::new() } pub fn e3(self) -> E3<T> { self } }
pub struct F1;
impl F1 { pub fn len(&self) -> usize { 1 } }
pub struct F2;
impl F2 { pub fn len(&self) -> isize { 1 } }
pub struct F3;
impl F3 { pub fn len(&self) -> bool { true } }
pub struct F4;
impl F4 { pub fn len(&self) -> Option<usize> { None } }
pub struct F5;
impl F5 { pub async fn len(&self) -> Option<String> { None } }
pub struct F6;
impl F6 { pub fn len(&self) -> usize { 1 } pub fn is_empty(&self) -> bool { false } }
struct F7;
impl F7 { pub fn len(&self) -> usize { 1 } }
fn g01<T>(a: u8) { h03(); }
pub fn g02<T>(a: u8) { h03(); }
fn g03<T>(a: PhantomData<T>) { h03(); }
fn g04<T>() where T: Default { let _: T = T::default(); }
fn h01() -> () {}
async unsafe extern "C" fn h02() -> () {}
fn h03() -> u8 { 1 }
///
fn i01() {}
/// See[^either] and \[^1] and [^1\].
fn i02() {}
/// See[^1].
fn i03() {}
/// A part.
///
fn i04() {}
/// ```
/// fn main() { let a = 1; }
/// ```
fn j01() {}
/// ```
/// fn main() {
///     unimplemented!();
/// }
/// ```
fn j02() {}
/// ```
/// #[macro_use] extern crate core;
/// fn main() { let a = 1; }
/// ```
fn j03() {}
#[cfg_attr(rustfmt, rustfmt_skip)] fn k01() {}
#[cfg_attr(rustfmt, rustfmt::skip)] fn k02() {}
struct ABC;
pub struct ABD;
struct AB;
struct ABc;
struct ABC1;
type ABE = u8;
pub type ABF = u8;
trait ABG { type ABH; const ABI: u8; }
impl ABG for u8 { type ABH = u8; const ABI: u8 = 1; }
enum ABJ { ABK, Abl, #[cfg(any())] ABM }
enum Abn { ABO(u8), ABP { a: u8 }, AB }
pub enum ABQ { ABR }
union ABS { a: u8 }
mod inner { pub struct ABT; pub(crate) struct ABU; pub struct ABV; }
pub use inner::ABV;
fn l01() { struct ABW; const ABX: u8 = 1; static ABY: u8 = 1; }
