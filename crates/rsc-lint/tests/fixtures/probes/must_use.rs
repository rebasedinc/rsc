//! Types that already must be used, and functions that change state.
#![warn(clippy::must_use_candidate, clippy::must_use_without_reason, clippy::double_must_use, clippy::must_use_unit)]
#![allow(unused, deprecated)]
#![feature(never_type)]
use std::convert::Infallible;
use std::ops::ControlFlow;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
#[must_use] pub struct M;
#[must_use = "why"] pub struct R;
#[cfg_attr(all(), must_use)] pub struct C1;
#[cfg_attr(any(), must_use)] pub struct C2;
pub struct P { pub a: u8 }
pub enum Never {}
pub enum Deep { A(Never), B(Infallible, u8) }
pub enum Half { A(Never), B }
pub struct Wrap(pub Never);
#[must_use] pub enum Gone {}
#[must_use] pub trait Marked {}
pub trait Above: Marked {}
pub trait Plain {}
impl Marked for u8 {}
impl Above for u8 {}
impl Plain for u8 {}
type Res<T, E = std::io::Error> = Result<T, E>;
type Nev<T, E = Never> = Result<T, E>;
type Swap<A, B> = Result<B, A>;
type Same = P;
type Mark = M;
pub enum Gen<T> { A(T) }

#[must_use] pub fn a01() -> M { M }
#[must_use] pub fn a02() -> R { R }
#[must_use] pub fn a03() -> C1 { C1 }
#[must_use] pub fn a04() -> C2 { C2 }
#[must_use] pub fn a05() -> P { P { a: 1 } }
#[must_use] pub fn a06() -> Never { todo!() }
#[must_use] pub fn a07() -> Result<(), Never> { Ok(()) }
#[must_use] pub fn a08() -> Result<(), Deep> { Ok(()) }
#[must_use] pub fn a09() -> Result<(), Half> { Ok(()) }
#[must_use] pub fn a10() -> Result<(), Wrap> { Ok(()) }
#[must_use] pub fn a11() -> Gone { todo!() }
#[must_use] pub fn a12() -> impl Marked { 1u8 }
#[must_use] pub fn a13() -> impl Above { 1u8 }
#[must_use] pub fn a14() -> impl Plain { 1u8 }
#[must_use] pub fn a15() -> Box<dyn Marked> { Box::new(1u8) }
#[must_use] pub fn a16() -> Box<dyn Above> { Box::new(1u8) }
#[must_use] pub fn a17() -> Box<dyn Iterator<Item = u8> + Send> { Box::new([1u8].into_iter()) }
#[must_use] pub fn a18() -> Box<dyn DoubleEndedIterator<Item = u8>> { Box::new([1u8].into_iter()) }
#[must_use] pub fn a19() -> impl DoubleEndedIterator<Item = u8> { [1u8].into_iter() }
#[must_use] pub fn a20() -> impl ExactSizeIterator<Item = u8> + Clone { [1u8].into_iter() }
#[must_use] pub fn a21() -> impl std::iter::FusedIterator<Item = u8> { [1u8].into_iter() }
#[must_use] pub fn a22() -> Res<u8> { Ok(1) }
#[must_use] pub fn a23() -> Nev<u8> { Ok(1) }
#[must_use] pub fn a24() -> Nev<M> { Ok(M) }
#[must_use] pub fn a25() -> Swap<Never, u8> { Ok(1) }
#[must_use] pub fn a26() -> Swap<u8, Never> { Err(1) }
#[must_use] pub fn a27() -> Same { P { a: 1 } }
#[must_use] pub fn a28() -> Mark { M }
#[must_use] pub fn a29() -> (u8, M) { (1, M) }
#[must_use] pub fn a30() -> ((), u8) { ((), 1) }
#[must_use] pub fn a32() -> [M; 0] { [] }
#[must_use] pub fn a33() -> [M; 0x2] { [M, M] }
#[must_use] pub fn a34() -> &'static M { &M }
#[must_use] pub fn a35() -> fn() -> M { a01 }
#[must_use] pub fn a36() -> impl Fn() -> u8 { || 1 }
#[must_use] pub fn a37() -> impl for<'a> Fn(&'a u8) -> &'a u8 { |x| x }
#[must_use] pub fn a38() -> Pin<Box<dyn std::future::Future<Output = u8> + Send>> { Box::pin(async { 1 }) }
#[must_use] pub fn a39() -> Option<M> { Some(M) }
#[must_use] pub fn a40() -> ControlFlow<u8> { ControlFlow::Break(1) }
#[must_use] pub fn a41() -> ControlFlow<Never, u8> { ControlFlow::Continue(1) }
#[must_use] pub fn a42() -> ControlFlow<Never, M> { ControlFlow::Continue(M) }
#[must_use] pub fn a43() -> std::io::Result<()> { Ok(()) }
#[must_use] pub fn a44() -> std::fmt::Result { Ok(()) }
#[must_use] pub fn a45() -> std::thread::Result<u8> { Ok(1) }
#[must_use] pub fn a46() -> Result<u8, std::string::ParseError> { Ok(1) }
#[must_use] pub fn a47() -> Result<Never, Never> { todo!() }
#[must_use] pub fn a48() -> Result<Never, u8> { todo!() }
#[must_use] pub fn a49() -> Result<(), Gen<Never>> { Ok(()) }
#[must_use] pub fn a50() -> Result<(), Gen<u8>> { Ok(()) }
#[must_use] pub fn a51() -> ! { loop {} }
#[must_use] pub async fn a53() {}
#[must_use] pub async fn a54() -> M { M }
#[must_use] pub async fn a55() -> u8 { 1 }
#[must_use = "x"] pub async fn a56() {}
#[must_use = "x"] pub fn a57() {}
#[must_use] pub fn a58<T>(t: T) -> T where T: Copy { t }
#[must_use] pub fn a59<T: Marked>(t: T) -> T { t }
#[must_use] pub fn a60() -> [Result<(), Never>; 2] { todo!() }
#[must_use] pub fn a61() -> Result<(), [Never; 1]> { todo!() }
#[must_use] pub fn a62() -> Result<(), [Never; 0]> { todo!() }
#[must_use] pub fn a63() -> Result<(), (u8, Never)> { todo!() }
#[must_use] pub fn a64() -> Result<(), Box<Never>> { todo!() }
#[must_use] pub fn a65() -> Result<(), &'static Never> { todo!() }
#[must_use] pub fn a66() -> Result<(), Option<Never>> { todo!() }
#[must_use] pub const fn a67() -> std::process::ExitCode { std::process::ExitCode::SUCCESS }
#[must_use] fn a68() -> u8 { #[must_use] fn inner() -> M { M } #[must_use] fn unit() {} 1 }
pub trait T1 { type Item: Marked; type Other; type Error;
    #[must_use] fn b01(&self) -> Self::Item;
    #[must_use] fn b02(&self) -> Self::Other;
    #[must_use] fn b03(&self) -> Result<(), Self::Error>;
    #[must_use] fn b04(&self) where Self: Sized {}
    #[must_use] fn b05(&self) -> Self where Self: Sized;
    #[must_use] fn b06(&self) -> impl Marked;
    fn b07(x: u8) -> u8 { x }
    fn b08(&self) -> u8 { 1 }
}
impl M { #[must_use] pub fn c01() -> Self { M } #[must_use] pub fn c02(self) -> Self { self } pub fn c03() -> Self { M } pub fn c04() -> u8 { 1 } pub fn c05(&self) -> u8 { 1 } pub fn c06(&mut self) -> u8 { 1 } }
impl P { #[must_use] pub fn c07() -> Self { P { a: 1 } } pub fn c08(&self) -> u8 { self.a } pub fn c09(self) -> u8 { self.a } }
impl T1 for P { type Item = u8; type Other = M; type Error = Never;
    fn b01(&self) -> Self::Item { 1 }
    #[must_use] fn b02(&self) -> Self::Other { M }
    #[must_use] fn b03(&self) -> Result<(), Self::Error> { Ok(()) }
    #[must_use] fn b05(&self) -> Self where Self: Sized { P { a: 1 } }
    fn b06(&self) -> impl Marked { 1u8 }
}
impl<T> Gen<T> { #[must_use] pub fn d01(self) -> Result<T, Never> { todo!() } #[must_use] pub fn d02(self) -> Result<T, T> { todo!() } }
#[must_use]
pub fn e01()
-> M
where u8: Copy { M }
#[must_use] /* note */ pub fn e02() {}
#[inline] #[must_use] pub fn e03() {}
/// Docs.
#[must_use] #[inline] pub fn e04() -> M { M }
unsafe extern "C" { #[must_use] fn ff() -> u8; }
pub mod m { #[must_use] pub fn e05() -> super::M { super::M } #[must_use] pub fn e06() -> crate::R { crate::R } pub fn e07() -> u8 { 1 } }
static mut N: usize = 0;
static A: AtomicUsize = AtomicUsize::new(0);
static L: [u8; 2] = [1, 2];
const K: u8 = 1;
fn id(x: u8) -> u8 { x }
pub fn g01() -> usize { A.fetch_add(1, Ordering::Relaxed) }
pub fn g02() -> usize { unsafe { N += 1; N } }
pub fn g03() -> usize { L.len() }
pub fn g04(x: u8) -> u8 { id(x) }
pub fn g05(x: u8) -> u8 { id(K) + x }
pub fn g06(x: Option<u8>) -> Option<u8> { x.map(id) }
pub fn g07(x: Option<u8>) -> Option<u8> { x.map(|y| id(y)) }
pub fn g08() -> *mut usize { unsafe { &raw mut N } }
pub fn g09(x: Box<std::cell::Cell<u8>>) -> u8 { x.get() }
pub fn g10(x: Vec<std::cell::RefCell<u8>>) -> usize { x.len() }
pub fn g11(x: &std::cell::Cell<u8>) -> u8 { x.get() }
pub fn g12(x: &P) -> u8 { x.a }
pub fn g13(x: &[P]) -> usize { x.len() }
pub fn g14(x: Gen<u8>) -> u8 { let Gen::A(y) = x; y }
pub fn g15(x: Gen<std::cell::Cell<u8>>) -> u8 { let Gen::A(y) = x; y.get() }
pub fn g16(x: &dyn Fn()) -> u8 { x(); 1 }
pub fn g17(_: &mut u8) -> u8 { 1 }
pub fn g18(x: Option<&mut u8>) -> bool { x.is_some() }
pub fn g19(x: (u8, &mut u8)) -> u8 { x.0 }
pub fn g20(x: *const u8) -> bool { x.is_null() }
pub fn g21(x: std::rc::Rc<std::cell::Cell<u8>>) -> u8 { x.get() }
pub fn g22(x: std::collections::HashMap<u8, u8>) -> usize { x.len() }
pub fn g23(x: u8) -> Option<u8> { Some(x) }
pub fn g24(x: u8) -> u8 { let mut y = x; y += 1; y }
pub fn g25(mut x: u8) -> u8 { x += 1; let z = &mut x; *z }
pub fn g26(x: P) -> u8 { let mut p = x; p.a = 1; p.a }
pub async fn g28() -> u8 { 1 }
pub fn g29() -> Never { todo!() }
pub fn g30() -> Result<u8, Never> { Ok(1) }
pub(crate) fn g31() -> u8 { 1 }

#[must_use] pub fn s001() -> std::ascii::EscapeDefault { todo!() }
#[must_use] pub fn s005() -> std::collections::binary_heap::IntoIter<u8> { todo!() }
#[must_use] pub fn s007() -> std::collections::binary_heap::PeekMut<'static, u8> { todo!() }
#[must_use] pub fn s036() -> std::collections::hash_map::RandomState { todo!() }
#[must_use] pub fn s102() -> std::iter::Rev<std::iter::Empty<u8>> { todo!() }
#[must_use] pub fn s150() -> std::slice::ChunksExactMut<'static, u8> { todo!() }
#[must_use] pub fn s201() -> std::sync::TryLockResult<u8> { todo!() }
#[must_use] pub fn s250() -> std::ffi::OsString { todo!() }
