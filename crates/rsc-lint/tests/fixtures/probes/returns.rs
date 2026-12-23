//! A `return` at the end of a body and a local that only holds the result, with temporaries that must live longer.
#![warn(clippy::needless_return, clippy::let_and_return)]
#![allow(unused)]
use std::cell::RefCell;
use std::sync::Mutex;
struct Foo<'a>(&'a u8);
impl Drop for Foo<'_> { fn drop(&mut self) {} }
impl<'a> Foo<'a> { fn new(x: &'a u8) -> Self { Foo(x) } fn v(&self) -> u8 { *self.0 } }
fn owned(x: &u8) -> u8 { *x }
fn a01() -> u8 { let x = 1; return Foo::new(&x).v(); }
fn a02() -> u8 { let x = Mutex::new(1); return *x.lock().unwrap(); }
fn a03() -> usize { let x = RefCell::new(vec![1u8]); return x.borrow().len(); }
fn a04() -> u8 { let x = 1; return owned(&x); }
fn a05() -> String { let x = String::new(); return x.trim().to_owned(); }
fn a06() -> u8 { let x = 1; return match owned(&x) { 1 => 2, _ => 3 }; }
fn a07(x: Option<u8>) -> u8 { return x.unwrap_or(1) + 2; }
fn a08(x: &Mutex<u8>) -> u8 { return if *x.lock().unwrap() == 1 { 2 } else { 3 }; }
fn a09() -> bool { let x = RefCell::new(1u8); return matches!(*x.borrow(), 1); }
fn a10(x: u8) { match x { 1 => {} 2 => return, _ => (), } }
fn a11(x: u8) -> u8 { match x { 1 => { return 1; } 2 => return 3, _ => 5, } }
fn a12(x: u8) { let f = || { return; }; let g = |a: u8| return; let h = || return 5; }
fn a13(x: u8) -> u8 { #[allow(unused)] return x; }
fn a14(x: u8) -> u8 { #[allow(unused)] if x == 1 { return 1; } else { return 2; } }
fn a15(x: u8) -> u8 { return (if x == 1 { 2 } else { 3 }) + 1; }
fn a16(x: u8) -> u8 { unsafe { return x; } }
fn a17(x: u8) { loop { return; } }
fn a18(x: u8) -> Vec<u8> { return vec![x]; }
fn a19(x: u8) -> u8 { return x;; ; }
fn a20(x: u8) -> u8 { 'a: { return x; } }
fn a21(m: &Mutex<Vec<u8>>) -> Option<u8> { return m.lock().unwrap().iter().copied().max(); }
fn a22(m: &Mutex<Vec<u8>>) -> Option<u8> { return m.lock().ok()?.pop(); }

use std::sync::Arc;
trait T {} struct S; impl T for S {}
fn mk() -> Vec<u8> { Vec::new() }
fn lt(x: &u8) -> &u8 { x }
fn l01() -> Vec<u8> { let x = mk(); x }
fn l02() -> String { let x = format!("a"); x }
fn l03() -> Vec<u8> { let x = vec![1]; x }
fn l04(a: &u8) -> &u8 { let x = lt(a); x }
fn l05(a: &mut u8) -> &mut u8 { let x = &mut *a; x }
fn l06(a: &String) -> &str { let x = a; x }
fn l07(a: Arc<S>) -> Arc<dyn T> { let x = a; x }
fn l08() -> Box<dyn T> { let x: Box<dyn T> = Box::new(S); x }
fn l09(a: Box<dyn T>) -> Box<dyn T> { let x = a; x }
fn l10(a: &u8) -> u8 { let x = *lt(a); x }
fn l11(a: u8) -> Option<u8> { let x = Some(a); x }
fn l12(a: u8) -> u8 { let x = (a + 1); x }
fn l13(a: u8) -> u8 { let x = a as u8; (x) }
fn l14(a: u8) -> u8 { let mut x = a; x }
fn l15(a: u8) -> u8 { let x = { a } + 1; x }
fn l16(a: u8) -> u8 { let f = |b: u8| { let x = b; x }; f(a) }
fn l17(m: &Mutex<u8>) -> u8 { let x = *m.lock().unwrap(); x }
fn l18(m: &RefCell<u8>) -> u8 { let x = m.borrow().clone(); x }
fn l19(a: u8) -> [u8; 2] { let x = [a, a]; x }
fn l20(a: &[u8; 2]) -> &[u8] { let x = a; x }
fn l21(a: u8) -> impl Fn(u8) -> u8 { let x = move |b| a + b; x }
fn l22(a: &[u8]) -> Option<u8> { let x = a.iter().copied().max(); x }
fn l23(a: &str) -> String { let x = a.to_owned(); x }
fn l24(a: &str) -> &str { let x = a.trim(); x }
fn l25(a: u8) -> u8 { let x = match a { 1 => 2, _ => 3 }; x }
fn l26(a: u8) -> Result<u8, String> { let x = Ok(a); x }
fn l27(a: (u8, u8)) -> u8 { let x = a.0; x }
fn l28(a: u8) -> u8 { let x = i32::from(a) as u8; x }
fn l29(a: u8) -> u8 { let ref x = a; *x }
fn l30(a: u8) -> u8 { let x = a /* c */; x }
fn l31(a: u8) -> u8 { let x = a; /* c */ x }
