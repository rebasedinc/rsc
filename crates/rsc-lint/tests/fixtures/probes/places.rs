//! Place rules: a field, a constant, a union or a reference decides what an expression changes.
#![warn(clippy::deref_addrof, clippy::let_unit_value, clippy::manual_swap, clippy::mem_replace_option_with_some)]
#![warn(clippy::mem_replace_with_default, clippy::missing_transmute_annotations, clippy::no_effect)]
#![warn(clippy::out_of_bounds_indexing, clippy::panicking_unwrap, clippy::self_assignment)]
#![warn(clippy::temporary_assignment, clippy::unnecessary_unwrap, clippy::unused_io_amount)]
#![allow(unused, unconditional_panic)]
use std::{io::{self, Read}, mem::{self, ManuallyDrop, transmute}};
#[derive(Clone, Copy)] pub struct P { a: u8, b: u8 }
union U { tup: ManuallyDrop<(P, u8)>, md: ManuallyDrop<[u8; 2]> }
const N: Option<u8> = None;
struct Held { option: Option<u8>, pair: (Option<u8>, u8) }
fn unit() {}
async fn wait() {}
fn a01() -> [u8; 2] { *&[0, 1] }
fn a02(a: u8) -> u8 { *&a + (*&(a + 1)) * 2 }
unsafe fn a03(u: &mut U) { unsafe { (*&mut u.tup).0.a = 1; } }
fn a04(p: &mut P) { (*&mut p.a) = 1; }
unsafe fn b01(u: &mut U) { unsafe { (*&mut u.md)[3] = 1; } }
fn b02() -> u8 { let a = [1, 2]; a[3] }
fn b03(a: [u8; 2]) -> u8 { a[1] }
fn b04() { [42u8; 5][1]; }
fn b05(a: u8) { a + 1; (a, 1); }
fn b06() { 1; }
fn c01() { if N.is_some() { N.unwrap(); } }
fn c02(o: Option<u8>) { if o.is_some() { o.unwrap(); } else { o.unwrap(); } }
fn c03(h: &Held) -> u8 { if h.option.is_some() { h.option.unwrap() } else { 1 } }
fn c04(h: &mut Held) -> u8 { if h.option.is_some() { h.option = None; h.option.unwrap() } else { 1 } }
fn c05(h: &mut Held) -> u8 { if h.pair.0.is_some() { h.pair = (None, 1); h.pair.0.unwrap() } else { 1 } }
fn c06(mut o: Option<u8>) -> u8 { if o.is_some() { o = None; o.unwrap() } else { 1 } }
impl Held { fn c07(&self) -> u8 { if self.option.is_none() { self.option.unwrap() } else { 1 } } }
fn d01(mut p: P) { p.a = p.a; p.a = p.b; }
fn d02(v: &mut [u8], f: fn() -> usize) { v[f()] = v[f()]; v[0] = v[0]; }
enum V { A() }
fn d03() { V::A() = V::A(); }
fn e01(s: &mut P) { struct W<'a> { inner: &'a mut P } W { inner: s }.inner.a = 1; }
fn e02() { P { a: 1, b: 2 }.a = 2; (1, 2).0 = 2; }
fn f01(mut a: u8, mut b: u8) { let t = a; a = b; b = t; }
fn f02(mut a: u8, mut b: u8, c: u8) { let t = a; a = c; b = t; }
fn f03(p: &mut P) { let t = p.a; p.a = p.b; p.b = t; }
fn g01(o: &mut Option<u8>) -> Option<u8> { mem::replace(o, Some(1)) }
fn g02(o: &mut Option<u8>) -> Option<u8> { mem::replace(o, None) }
fn g03(o: &mut String) -> String { mem::replace(o, String::default()) }
fn g04(o: &mut String) { let _ = mem::replace(o, String::new()); mem::replace(o, String::new()); }
fn g05(mut o: Option<u8>) -> Option<u8> { mem::replace(&mut o, Some(1)) }
fn g06(mut o: String) -> String { mem::replace(&mut o, String::new()) }
fn h01(a: u32) -> f32 { unsafe { transmute(a) } }
fn h02(a: u32) -> f32 { let b: f32 = unsafe { transmute(a) }; b }
fn h03(a: u32) -> f32 { unsafe { transmute::<u32, f32>(a) } }
fn h04(a: u32) { let _ = unsafe { transmute::<_, f32>(a) }; }
fn h05(a: u32) { let b = unsafe { mem::transmute::<_, f32>(a) }; }
fn h06(a: u32) { let b = unsafe { std::mem::transmute::<_, f32>(a) }; }
fn i01() { let a = unit(); let b = wait(); drop(b); }
fn i02(c: bool) { let a = if c { unit() } else { unit() }; }
fn i03() { let a: () = Default::default(); }
fn i04(c: bool) { let a = if c { unit() } else { unknown() }; }
fn unknown<T: Default>() -> T { T::default() }
macro_rules! bail { ($e:expr) => { return $e } }
fn i05(c: u8) -> u8 { let a = if c < 1 { bail!(1); } else if c < 2 { 3 } else { 2 }; a }
fn i06(c: Result<u8, u8>) -> u8 { let a = match c { Ok(x) => x, Err(_) => bail!(1) }; a }
fn i07(c: u8) { let a = match c { 1 => { let _ = dbg!(c); } _ => unit() }; }
struct Own;
impl Own { fn read(&mut self, _: &mut [u8]) -> io::Result<usize> { Ok(1) } }
fn j01(o: &mut Own, b: &mut [u8]) { o.read(b).unwrap(); }
fn j02(o: &mut std::fs::File, b: &mut [u8]) { o.read(b).unwrap(); }
fn k01(a: u8, b: u8, c: u8) -> u8 { *&(a + b) * c }
fn k02(o: Option<u8>) -> u8 { if o.is_none() { 0 } else { o.unwrap() } }
fn k03() { let a = unit(); let f = || a; f(); }
