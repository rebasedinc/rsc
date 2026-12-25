//! Code that a rule leaves alone, beside the nearest code that it reports. Subrosa has each quiet form.
#![warn(clippy::borrow_deref_ref, clippy::deref_addrof, clippy::explicit_auto_deref, clippy::if_same_then_else)]
#![warn(clippy::manual_slice_fill, clippy::map_identity, clippy::map_or_identity, clippy::option_map_or_none)]
#![warn(clippy::or_fun_call, clippy::type_complexity, clippy::unit_arg, clippy::unit_cmp)]
#![warn(clippy::unnecessary_lazy_evaluations)]
#![allow(unused)]
use std::{fs::File, io::Read, sync::Arc};
struct Table(u8);
struct Writer(bool);
impl Writer { fn bool(&mut self, v: bool) {} fn unit(&mut self, v: ()) {} fn both(&mut self, v: (), n: u8) {} }
struct Krate { done: bool }
struct Cx(u8);
impl Cx { fn get<T: Default>(&self, k: &u8) -> T { made() } fn lower<T: Default>(&self, k: &u8) -> T { made() } }
fn krate() {}
fn made<T: Default>() -> T { T::default() }
fn slow(a: u8) -> u8 { a }
fn whole(t: &Table) -> u8 { t.0 }
fn words(t: &str) -> usize { t.len() }
fn table() -> Result<Arc<Table>, u8> { Err(1) }
fn text() -> Result<String, u8> { Err(1) }
fn a01(w: &mut Writer, krate: &Krate) { w.bool(krate.done); w.unit(()); let u = (); w.unit(u); }
fn a02(w: &mut Writer) { w.unit(krate()); }
fn a03(w: &mut Writer) { w.both(krate(), 1); }
fn a04(w: &mut Writer) { w.unit(made()); }
fn a05(w: &mut Writer) -> Option<()> { w.unit(Some(())?); None }
fn a06(krate: Krate, other: Krate) { let a = krate.done == other.done; }
fn a07() { let a = krate() == krate(); }
fn b01(file: &File, out: &mut [u8]) { (&*file).read_exact(out); }
fn b02(mut file: &File, out: &mut [u8]) { (&*file).read_exact(out); }
fn b03(x: &u8) { let a = &*x; let b = &mut &*x; let ref mut c = &*x; let d = *&*x; let e = &*(x); }
fn b04(x: &u8) { let a = || &*x; let b = |y: &u8| { let z = &*y; }; }
fn b05(x: &mut u8, y: &&u8, z: *const u8) { let a = &*x; let b = &**y; let c = unsafe { &*z }; let d = &*y; }
fn b06(x: &(&u8, u8)) { let a = &*x.0; let b = || &*x.0; }
fn c01() -> Result<u8, u8> { Ok(whole(&*table()?)) }
fn c02() -> Result<usize, u8> { Ok(words(&*text()?)) }
fn c03(b: bool, x: Arc<Table>, y: Arc<Table>) -> u8 { whole(&*if b { x } else { y }) }
fn c04(x: Arc<Table>) -> u8 { whole(&*{ x }) }
fn c05(x: Arc<Table>) -> u8 { whole(&*x) }
async fn c06(x: std::future::Ready<Arc<Table>>) -> u8 { whole(&*x.await) }
async fn c07(x: std::future::Ready<String>) -> usize { words(&*x.await) }
fn d01(cx: &Cx, b: bool) -> u8 { if b { cx.get::<u8>(&1) } else { cx.lower::<u8>(&1) } }
fn d02(cx: &Cx, b: bool) -> u8 { if b { cx.get::<u8>(&1) } else { cx.get::<u8>(&1) } }
fn d03(cx: &Cx, b: bool) -> u16 { if b { cx.get::<u8>(&1).into() } else { cx.get::<u16>(&1) } }
fn e01(mut v: Vec<(u8, u8)>) { for (_, x) in &mut v { *x = 1; } }
fn e02(mut v: Vec<u8>) { for x in &mut v { *x = 1; } }
fn f01(a: Option<(u8, u8)>) -> (Option<u8>, u8) { a.map_or((None, 1), |(x, y)| (Some(x), y)) }
fn f02(a: Option<(u8, u8)>) -> Option<u8> { a.map_or(None, |(x, y)| Some(x)) }
fn g01(s: &str) -> (&str, &str) { s.split_once('@').map_or(("", s), |(a, b)| (a, b)) }
fn g02(a: Option<(u8, u8)>) -> (u8, u8) { a.map_or((1, 1), |(x, y)| (x, y)) }
fn g03(a: Option<&'static str>) -> &'static str { a.map_or("", |x| x) }
fn g04<'a>(a: Option<&'a String>, b: &'a String) -> &'a str { let c = a.map(|x| x); let d = a.map_or(b, |x| x); a.map_or("", |x| x) }
fn g05(a: Option<Box<u8>>, b: Box<dyn std::fmt::Debug>) -> Box<dyn std::fmt::Debug> { a.map_or(b, |x| x) }
fn g06<T>(a: Option<T>) -> Option<T> { a.map(|x| x) }
fn h01(a: Option<bool>, b: u8) -> bool { a.unwrap_or(matches!(b, 1 | 2)) }
fn h02(a: Option<bool>, b: u8) -> bool { a.unwrap_or(matches!(slow(b), 1 | 2)) }
async fn h03(a: Option<u8>, f: impl Future<Output = u8>) -> u8 { a.unwrap_or(f.await) }
async fn h04(a: Option<u8>, f: std::future::Ready<u8>) -> Option<u8> { a.and(Some(slow(f.await))) }
fn h05(a: Option<u8>) -> u8 { a.unwrap_or({ for i in 0..slow(1) {} slow(1) }) }
fn h06(a: Option<u8>) -> u8 { a.unwrap_or({ krate(); slow(1) }) }
fn i01(a: Option<u8>, b: u8) -> bool { a.map_or_else(|| matches!(b, 1), |x| x > 1) }
fn i02(a: Option<u8>, b: u8) -> bool { a.map_or_else(|| b == 1, |x| x > 1) }
fn i03(a: Option<bool>, b: u8) -> bool { a.unwrap_or_else(|| matches!(b, 1)) }
fn j01(f: impl Fn(&mut Table, &Table) -> Result<(Option<Arc<Table>>, Vec<Table>), Vec<String>>) {}
fn j02(f: Box<dyn Fn(&mut Table, &Table) -> Result<(Option<Arc<Table>>, Vec<Table>), Vec<String>>>) {}
fn j03(f: Result<(Option<impl Fn(&Table) -> Result<Vec<Vec<Table>>, u8>>, Option<Arc<Table>>, Option<Vec<Arc<Table>>>), Vec<String>>) {}
