//! The rules on calls of `Option` and `Result`: the types, the later uses and the place of a call decide the report.
#![warn(clippy::bind_instead_of_map, clippy::err_expect, clippy::filter_map_identity, clippy::flat_map_identity)]
#![warn(clippy::manual_ok_or, clippy::manual_option_zip, clippy::map_identity, clippy::map_or_identity)]
#![warn(clippy::needless_option_as_deref, clippy::needless_option_take, clippy::obfuscated_if_else, clippy::ok_expect)]
#![warn(clippy::option_as_ref_deref, clippy::option_filter_map, clippy::option_if_let_else, clippy::option_map_or_none)]
#![warn(clippy::option_zip_none)]
#![warn(clippy::or_then_unwrap, clippy::result_filter_map, clippy::result_map_or_into_option, clippy::some_filter)]
#![warn(clippy::unnecessary_first_then_check, clippy::unnecessary_get_then_check, clippy::unnecessary_lazy_evaluations)]
#![warn(clippy::unnecessary_literal_unwrap, clippy::unnecessary_option_map_or_else, clippy::unnecessary_result_map_or_else)]
#![warn(clippy::unnecessary_cast, clippy::unnecessary_wraps, clippy::while_let_on_iterator)]
#![allow(unused)]
use std::{ffi::OsString, ops::Deref, path::{Path, PathBuf}, rc::Rc};
#[derive(Clone, Copy, Debug, PartialEq)] pub struct P(u8);
pub struct Mine(u8);
impl Mine {
    fn map(self, f: impl Fn(u8) -> u8) -> u8 { f(self.0) }
    fn take(&mut self) -> u8 { self.0 }
    fn unwrap_or_else(self, f: impl Fn() -> u8) -> u8 { f() }
    fn ok(self) -> Result<u8, u8> { Ok(self.0) }
}
pub struct Own(String);
impl Deref for Own { type Target = str; fn deref(&self) -> &str { &self.0 } }
pub struct Text(String);
impl Text { fn as_str(&self) -> &str { &self.0 } fn deref(&self) -> &str { &self.0 } }
pub struct Maps;
impl Maps { fn map(self, f: impl Fn(u8) -> u8) -> Option<u8> { Some(f(1)) } }
pub struct Turns(u8);
impl Turns { fn next(&mut self) -> Option<u8> { Some(self.0).filter(|x| *x > 1) } }
fn see<T>(_: T) {}
fn byte() -> u8 { 1 }
const N: u8 = 3;

// unnecessary_literal_unwrap
fn a01() -> u8 { Some(1).unwrap() }
fn a02(x: u8) -> u8 { Some(x).expect("a") }
fn a03(x: u8) -> u8 { Ok::<u8, u8>(x).unwrap_or(2) }
fn a04(x: u8) { let v = Some(x); see(v.unwrap()); }
fn a05(x: u8) { let mut v = Some(x); v = None; see(v.unwrap()); }
fn a06(x: u8) -> u8 { Err::<u8, u8>(x).unwrap_err() }
fn a07() -> u8 { None::<u8>.unwrap_or(2) }
fn a08() -> u8 { None::<u8>.unwrap_or_default() }
fn a09(x: u8) -> u8 { Some(x).unwrap_or_else(|| byte()) }
fn a10() { let v: Option<u8> = None; v.unwrap() ; }
fn a11(x: u8) -> u8 { unsafe { Some(x).unwrap_unchecked() } }
fn a12(m: Mine) -> u8 { Some(m).unwrap().0 }
fn a13(x: u8) -> String { Some(x + 1).unwrap().to_string() }
fn a14(x: u8) -> u8 { unsafe { let y = x + 1; Some(y).unwrap_unchecked() } }
fn a15(x: u8) -> u8 { let y = unsafe { Some(x).unwrap_unchecked() } + 1; y }
// The compiler removes one of two locals before Clippy runs.
fn a16(x: Option<u8>) -> u8 { #[cfg(all())] let v = x; #[cfg(any())] let v: Option<u8> = None; v.unwrap_or(2) }
fn a17(x: Option<u8>) -> u8 { #[cfg(any())] let v = x; #[cfg(all())] let v: Option<u8> = None; v.unwrap_or(2) }

// bind_instead_of_map
fn b01(x: Option<u8>) -> Option<u8> { x.and_then(|v| Some(v + 1)) }
fn b02(x: Option<u8>) -> Option<u8> { x.and_then(|v| if v > 1 { Some(v) } else { None }) }
fn b03(x: Option<u8>) -> Option<u8> { x.and_then(|v| if v > 1 { Some(v) } else { Some(2) }) }
fn b04(x: Result<u8, u8>) -> Result<u8, u8> { x.and_then(|v| Ok(v + 1)) }
fn b05(x: Result<u8, u8>) -> Result<u8, u8> { x.or_else(|v| Err(v + 1)) }
fn b06(x: Option<u8>) -> Option<u8> { x.and_then(|v| { let w = v.checked_add(1)?; Some(w) }) }
fn b07(x: Option<u8>) -> Option<u8> { x.and_then(|v| { if v > 1 { return Some(1); } Some(v) }) }
fn b08(x: Option<u8>) -> Option<u8> { x.and_then(Some) }
fn b09(x: Option<u8>) -> Option<u8> { x.and_then(|v| match v { 1 => Some(2), n => Some(n) }) }

// obfuscated_if_else
fn c01(a: bool) -> u8 { a.then_some(1).unwrap_or(2) }
fn c02(a: bool) -> u8 { a.then(|| byte()).unwrap_or(2) }
fn c03(a: u8, b: u8) -> u8 { (a < b).then_some(a).unwrap_or(b) }
fn c04(a: bool) -> u8 { a.then_some(1).unwrap_or_else(|| byte()) }
fn c05(a: bool) -> u8 { a.then_some(1).unwrap_or_default() }
fn c06(a: bool) -> u8 { a.then_some(1).unwrap_or(2) + 1 }
fn c07(a: bool) { a.then_some(1).unwrap_or(2); }
fn c08(a: bool) -> Option<u8> { a.then(|| byte()).or(Some(2)) }

// option_filter_map, result_filter_map
fn d01(x: Vec<Option<u8>>) -> Vec<u8> { x.into_iter().filter(|v| v.is_some()).map(|v| v.unwrap()).collect() }
fn d02(x: Vec<Option<u8>>) -> Vec<u8> { x.into_iter().filter(Option::is_some).map(Option::unwrap).collect() }
fn d03(x: Vec<Result<u8, u8>>) -> Vec<u8> { x.into_iter().filter(|v| v.is_ok()).map(|v| v.unwrap()).collect() }
fn d04(x: &[Option<u8>]) -> Vec<u8> { x.iter().filter(|v| v.is_some()).map(|v| v.unwrap()).collect() }
fn d05(x: Vec<Option<u8>>) -> Vec<u8> { x.into_iter().filter(|v| v.is_none()).map(|v| v.unwrap_or(1)).collect() }
fn d06(x: Vec<Result<u8, u8>>) -> usize { x.into_iter().filter(|v| v.is_ok()).map(|v| v.unwrap_or(1)).count() }

// unnecessary_lazy_evaluations
fn e01(x: Option<u8>) -> u8 { x.unwrap_or_else(|| 2) }
fn e02(x: Option<u8>) -> u8 { x.unwrap_or_else(|| byte()) }
fn e03(x: Option<P>, p: &(P, P)) -> P { x.unwrap_or_else(|| p.0) }
fn e04(x: Option<u8>, v: &[u8]) -> u8 { x.unwrap_or_else(|| v[0]) }
fn e05(x: Option<u8>, a: u8, b: u8) -> u8 { x.unwrap_or_else(|| a / b) }
fn e06(x: Option<u8>, a: u8) -> u8 { x.unwrap_or_else(|| a / 2) }
fn e07(x: Option<usize>, v: &[u8]) -> usize { x.unwrap_or_else(|| v.len()) }
fn e08(x: Option<usize>, v: Vec<u8>) -> usize { x.unwrap_or_else(|| v.len()) }
fn e09(x: Option<u8>) -> Result<u8, u8> { x.ok_or_else(|| 2) }
fn e10(x: Option<u8>) -> Result<u8, P> { x.ok_or_else(|| P(2)) }
fn e11(x: Option<u8>) -> Result<u8, String> { x.ok_or_else(|| String::new()) }
fn e12(x: Option<u8>) -> Option<u8> { x.or_else(|| Some(2)) }
fn e13(x: Option<u8>) -> Option<u8> { x.and_then(|_| None) }
fn e14(x: Result<u8, u8>) -> u8 { x.unwrap_or_else(|_| 2) }
fn e15(x: Result<u8, u8>) -> u8 { x.unwrap_or_else(|e| e) }
fn e16(x: Result<u8, u8>) -> Result<u8, u8> { x.or_else(|_| Ok(2)) }
fn e17(a: bool) -> Option<u8> { a.then(|| 2) }
fn e18(a: bool, x: u8) -> Option<u8> { a.then(|| x - 1) }
fn e19(a: bool, s: &[u8]) -> Option<u8> { a.then(|| s[1]) }
fn e20(x: &mut Option<u8>) -> &mut u8 { x.get_or_insert_with(|| N) }
fn e21(x: Option<u8>) -> u8 { x.map_or_else(|| 1, |v| v + 1) }
fn e22(x: Option<u8>, y: Rc<u8>) -> u8 { x.unwrap_or_else(|| *y) }
fn e23(x: Option<String>, y: String) -> String { x.unwrap_or_else(|| y) }
fn e24(x: Option<&'static str>) -> &'static str { x.unwrap_or_else(|| "a") }
fn e25(m: Mine) -> u8 { m.unwrap_or_else(|| 2) }
fn e26(x: Option<u8>, a: usize) -> u8 { x.unwrap_or_else(|| a as u8) }
fn e27(a: bool, x: Option<u8>) -> Option<u8> { a.then(|| x?.checked_add(1)).flatten() }
fn e28(x: Option<i8>, a: i8) -> i8 { x.unwrap_or_else(|| a / 2) }
fn e29(x: Option<i8>, a: i8) -> i8 { x.unwrap_or_else(|| a / -1) }
fn e30(x: Option<i8>, a: i8) -> i8 { x.unwrap_or_else(|| a.max(1) / 2) }
fn e31(x: Option<i8>, a: i8) -> i8 { x.unwrap_or_else(|| (a + 1) / 2) }
fn e32(x: Option<i8>, a: i8) -> i8 { x.unwrap_or_else(|| (a & 1) / 2) }
fn e33(x: Option<u32>, a: u32) -> u32 { x.unwrap_or_else(|| a << 3) }
fn e34(x: Option<u32>, a: u32) -> u32 { x.unwrap_or_else(|| a << 32 - 1) }
fn e35(x: Option<f32>, a: f32) -> f32 { x.unwrap_or_else(|| a / 0.0 + 1.0) }
fn e36(x: Option<(u8, u8)>, a: u8) -> (u8, u8) { x.unwrap_or_else(|| (a, 1)) }
fn e37(x: Option<Vec<u8>>) -> Vec<u8> { x.unwrap_or_else(|| Vec::new()) }
fn e38(x: Option<Rc<u8>>, y: &Rc<u8>) -> Rc<u8> { x.unwrap_or_else(|| Rc::clone(y)) }
fn e39(x: Option<bool>, y: &P, z: P) -> bool { x.unwrap_or_else(|| *y == z) }
fn e40(x: Option<bool>, y: u8, z: u8) -> bool { x.unwrap_or_else(|| y == z && !(y > 2)) }
fn e41(x: Option<bool>, y: &str) -> bool { x.unwrap_or_else(|| y == "a") }
// `map_unwrap_or` owns a call after `map`, also when it is off.
fn e42(x: Option<usize>, y: &str) -> usize { x.map(|v| v + 1).unwrap_or_else(|| y.len()) }
fn e43(x: Result<usize, u8>, y: &str) -> usize { x.map(|v| v + 1).unwrap_or_else(|_| y.len()) }
fn e44(x: Option<usize>, y: &str) -> usize { x.map(|v| v + 1).filter(|v| *v > 1).unwrap_or_else(|| y.len()) }
fn e45(x: Option<usize>, y: &str) -> usize { (x.map(|v| v + 1)).unwrap_or_else(|| y.len()) }
fn e46(m: Maps) -> u8 { m.map(|v| v + 1).unwrap_or_else(|| 2) }
fn e47(x: Option<u8>) -> u8 { dbg!(x).map(|v| v + 1).unwrap_or_else(|| 2) }
fn e48(x: Vec<Option<u8>>) -> u8 { x[0].map(|v| v + 1).unwrap_or_else(|| 2) }

// option_map_or_none, result_map_or_into_option, manual_ok_or, or_then_unwrap
fn f01(x: Option<u8>) -> Option<u8> { x.map_or(None, |v| Some(v + 1)) }
fn f02(x: Option<u8>) -> Option<u8> { x.map_or(None, |v| v.checked_add(1)) }
fn f03(x: Result<u8, u8>) -> Option<u8> { x.map_or(None, Some) }
fn f04(x: Option<u8>) -> Result<u8, u8> { x.map_or(Err(1), Ok) }
fn f05(x: Option<u8>) -> Result<u8, u8> { x.map_or(Err(1), |v| Ok(v)) }
fn f06(x: Option<u8>) -> u8 { x.or(Some(2)).unwrap() }
fn f07(x: Result<u8, u8>) -> u8 { x.or(Ok::<u8, u8>(2)).unwrap() }
fn f08(x: Option<u8>, y: Option<u8>) -> u8 { x.or(y).unwrap() }
fn f09(x: Result<u8, u8>) -> u8 { x.ok().expect("a") }
fn f10(x: Result<u8, u8>) -> u8 { x.err().expect("a") }
fn f11(x: Result<u8, Mine>) -> u8 { x.ok().expect("a") }
fn f12(x: Mine) -> u8 { x.ok().expect("a") }

// needless_option_take, needless_option_as_deref, option_as_ref_deref
fn g01(x: Option<&u8>) { see(x.as_deref()); }
fn g02(x: &Option<u8>) -> Option<u8> { x.as_ref().take().copied() }
fn g03(x: Option<String>) -> Option<usize> { x.as_ref().map(|s| s.as_str()).map(str::len) }
fn g04(x: Option<String>) -> Option<usize> { x.as_ref().map(String::as_str).map(str::len) }
fn g05(x: Option<Text>) -> Option<usize> { x.as_ref().map(|s| s.as_str()).map(str::len) }
fn g06(x: Option<Own>) -> Option<usize> { x.as_ref().map(|s| s.deref()).map(str::len) }
fn g07(x: Option<Text>) -> Option<usize> { x.as_ref().map(|s| s.deref()).map(str::len) }
fn g08(x: &Option<PathBuf>) -> Option<&Path> { x.as_ref().map(|p| p.as_path()) }
fn g09(x: &mut Option<Vec<u8>>) -> Option<&mut [u8]> { x.as_mut().map(|p| p.as_mut_slice()) }
fn g10(x: &Option<Box<u8>>) -> Option<&u8> { x.as_ref().map(|p| &**p) }
fn g11(x: &Option<OsString>) -> Option<usize> { x.as_ref().map(|p| p.len()) }
fn g12(mut m: Mine) -> u8 { m.take() }
fn g13(mut x: Option<&mut u8>) { see(x.as_deref_mut()); }
fn g14(mut x: Option<&mut u8>) { see(x.as_deref_mut()); see(x); }
fn g15(mut x: Option<&mut u8>) { see(x.as_deref_mut()); #[cfg(any())] see(x); }

// some_filter, option_zip_none, manual_option_zip
fn h01(x: u8) -> Option<u8> { Some(x).filter(|v| *v > 1) }
fn h02(x: u8) -> Option<u8> { Some(x).filter(|_| x > 1) }
fn h03(x: Option<u8>) -> Option<(u8, u8)> { x.zip(None) }
fn h04(x: Option<u8>, y: Option<u8>) -> Option<(u8, u8)> { x.and_then(|a| y.map(|b| (a, b))) }
fn h05(x: Option<u8>, y: Option<u8>) -> Option<(u8, u8)> { x.and_then(|a| y.map(|b| (b, a))) }
fn h06(x: Option<u8>, y: &Vec<Option<u8>>) -> Option<(u8, u8)> { x.and_then(|a| y[0].map(|b| (a, b))) }
fn h07(x: Option<u8>) -> Option<(u8, u8)> { Option::zip(x, None) }

// unnecessary_get_then_check, unnecessary_first_then_check
fn i01(x: &[u8]) -> bool { x.get(1).is_some() }
fn i02(x: &Vec<u8>, i: usize) -> bool { x.get(i).is_none() }
fn i03(x: &std::collections::HashMap<u8, u8>) -> bool { x.get(&1).is_some() }
fn i04(x: &std::collections::VecDeque<u8>) -> bool { x.get(1).is_some() }
fn i05(x: &[u8]) -> bool { x.first().is_none() }
fn i06(x: &str) -> bool { x.get(1..).is_some() }
fn i07(x: &std::collections::BTreeSet<u8>) -> bool { x.first().is_some() }

// map_identity and its neighbors
fn j01(x: Option<u8>) -> Option<u8> { x.map(|v| v) }
fn j02(x: &[u8]) -> Vec<&u8> { x.iter().map(|v| v).collect() }
fn j03(x: Vec<(u8, u8)>) -> Vec<(u8, u8)> { x.into_iter().map(|(a, b)| (a, b)).collect() }
fn j04(x: Vec<(u8, u8)>) -> Vec<(u8, u8)> { x.into_iter().map(|(a, b)| (b, a)).collect() }
fn j05(x: &[(u8, u8)]) -> Vec<(&u8, &u8)> { x.iter().map(|(a, b)| (a, b)).collect() }
fn j06(x: Result<u8, u8>) -> Result<u8, u8> { x.map_err(|e| e) }
fn j07(x: Option<&u8>) -> Option<&u8> { x.map(|v| v) }
fn j08(x: Option<&u8>) -> bool { x.map(|v| v).is_some() }
fn j09(m: Mine) -> u8 { m.map(|v| v) }
fn j10(x: Vec<Vec<u8>>) -> usize { x.into_iter().flat_map(|v| v).count() }
fn j11(x: Vec<Option<u8>>) -> usize { x.into_iter().filter_map(|v| v).count() }
fn j12(x: Vec<Option<u8>>) -> usize { x.into_iter().filter_map(std::convert::identity).count() }
fn j13(x: Option<u8>) -> u8 { x.map_or(1, |v| v) }
fn j14(x: Option<u8>) -> u8 { x.map_or_else(|| byte(), |v| v) }
fn j15(x: Result<u8, u8>) -> u8 { x.map_or_else(|e| e + 1, |v| v) }
fn j16(x: Option<&String>) -> &str { x.map_or("", |v| v) }
fn j17(x: Option<Box<u8>>) -> Option<Box<dyn std::any::Any>> { x.map(|v| v as _) }
fn j19(x: Option<&u8>) -> &u8 { x.map_or(&2, |v| v) }
fn j20(x: Option<&str>) -> &str { x.map_or("", |v| v) }
fn j21(x: Option<&str>) { let y: &str = x.map_or("", |v| v); see(y); }
fn j22(x: Option<&mut u8>) -> Option<&mut u8> { x.map(|v| v) }
fn j23(x: Result<&u8, u8>) -> Result<&u8, u8> { x.map(|v| v) }
fn j24(x: Option<&str>) { let y = x.map_or("", |v| v); see(y); }
fn j25<'a>(x: Result<&'a str, u8>) -> &'a str { x.map_or_else(|_| "a", |v| v) }
fn j26(x: Option<&String>) -> Option<&str> { x.map(|v| v as _) }
fn j27(x: Option<&'static str>, y: &mut Vec<Option<&'static str>>) { y.push(x.map(|v| v)); }
fn j28(x: Option<&'static str>) -> Vec<Option<&'static str>> { vec![x.map(|v| v)] }
fn j29(x: Option<&'static str>) -> (Option<&'static str>, u8) { (x.map(|v| v), 1) }
fn j30(x: Option<Box<u8>>) -> Option<Box<u8>> { x.map(|v| v) }
fn j31(x: Option<(u8, u8)>) -> Option<(u8, u8, u8)> { x.map(|(a, b)| (a, b, u8::MAX)) }
fn j32(x: Option<[u8; 2]>) -> Option<[u8; 3]> { x.map(|[a, b]| [u8::MAX, a, b]) }
fn j33(x: Option<((u8, u8), u8)>) -> Option<((u8, u8), u8)> { x.map(|((a, b), c)| ((a, b), c)) }
fn j34(x: Option<((u8, u8), u8)>) -> Option<(u8, u8, u8)> { x.map(|((a, b), c)| (a, b, c)) }
fn j18(x: Option<u8>) -> Option<u8> { x.map(|v: u8| v) }

// unnecessary_wraps
fn k01(a: bool) -> Option<u8> { if a { panic!("a") } Some(1) }
fn k02(a: bool) -> Option<u8> { if a { return Some(unreachable!("a {}", 1)); } Some(1) }
fn k03(a: bool) -> Result<u8, u8> { if a { todo!("a") } else { Ok(1) } }

// option_if_let_else: the default value reads a field or a length. A branch can take the outer local that it hides.
pub struct S { a: Option<u8>, b: u8, c: Rc<P> }
impl S {
    fn l01(&self) -> u8 { if let Some(x) = self.a { x } else { self.b } }
    fn l02(&self) -> u8 { if let Some(x) = self.a { x } else { self.c.0 } }
}
fn l03(o: Option<u8>, s: &S) -> u8 { if let Some(x) = o { x + s.b } else { s.b } }
fn l04(o: Option<u8>, s: &(u8, u8)) -> u8 { if let Some(x) = o { x } else { s.1 } }
fn l05(o: Option<usize>, v: &[u8]) -> usize { if let Some(x) = o { x } else { v.len() } }
fn l06(o: Option<usize>, s: String) -> usize { if let Some(x) = o { let s = s; s.len() + x } else { s.len() } }
fn l07(o: Option<usize>, s: String) -> usize { if let Some(x) = o { let s = "a"; s.len() + x } else { s.len() } }

// The compiler removes code before Clippy runs. A name means the declaration that stays.
fn m01(x: u64) -> u32 { #[cfg(all())] let v = x; #[cfg(any())] let v: u32 = 1; v as u32 }
fn m02(x: u64) -> u64 { #[cfg(all())] let v = x; #[cfg(any())] let v: u32 = 1; v as u64 }
fn m03(x: Turns) { #[cfg(all())] let mut v = x; #[cfg(any())] let mut v = [1u8].iter(); while let Some(a) = v.next() { see(a) } }
fn m04(#[cfg(all())] x: Option<u8>, #[cfg(any())] x: u8) -> u8 { x.unwrap_or_else(|| 2) }

// A cast of a raw pointer to its own type. The name of an alias, `_` and a type below a `cfg` state an intent.
mod held { pub struct Cell<T>(pub T); #[cfg(all())] pub struct Gated; pub type Byte = u8; }
fn n01<T>(p: *const u8, q: *mut T, c: *mut held::Cell<T>) { p as *const u8; (q as *mut T).is_null(); c as *mut held::Cell<T>; p as *const u8 as *const u8; }
fn n02(p: *const u8, v: &mut Vec<u8>, s: &[[u8; 2]]) { p as *const _; p as *const held::Byte; p as *mut u8; v.as_mut_ptr() as *mut u8; s.as_ptr() as *const [u8; 2]; }
fn n03(g: *const held::Gated, b: *const held::Byte) { g as *const held::Gated; b as *const u8; }
