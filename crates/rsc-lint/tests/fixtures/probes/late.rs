//! A late `let` moves to its first assignment only when the order of the destructors stays the same.
#![warn(clippy::needless_late_init)]
#![allow(unused)]
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
struct S;
impl Drop for S { fn drop(&mut self) {} }
fn a01() { let x; let y = 1; x = S; }
fn a02() { let x; let y = "2"; x = S; }
fn a03() { let x; let y = String::new(); x = S; }
fn a04() { let x; let y = vec![3.0]; x = S; }
fn a05() { let x; let y = HashMap::<usize, usize>::new(); x = S; }
fn a06() { let x; let y = BTreeMap::<usize, usize>::new(); x = S; }
fn a07() { let x; let y = HashSet::<usize>::new(); x = S; }
fn a08() { let x; let y = BTreeSet::<usize>::new(); x = S; }
fn a09() { let x; let y = Box::new(4); x = S; }
fn a10() { let x; let y = S; x = S; }
fn a11() { let x; let (a, b) = (1u8, S); x = S; }
fn a12() { let x; let (a, b) = (1u8, 2u8); x = S; }
fn a13(c: bool) { let x; if c { x = 1; } else { std::process::exit(1) } }
fn a14(c: bool) { let x: u8; loop { if c { x = 1; break; } } }
fn a15(c: bool) { let x: u8; let y; if c { y = 2; x = 1; } else { y = 3; x = 2; } }
fn a16(c: bool) { let x; let y; if c { y = 2; x = 1; } else { y = 3; x = 2; }; }
fn a17(c: Option<u8>) { let x; match c { Some(v) => { x = v } None => return } }
fn a18(c: Option<u8>) -> u8 { let x; if let Some(v) = c { x = v } else { x = 1 } x }
fn a20(c: bool) { let x; if c { x = (1); } else { (x = 2) } }

struct D(u8);
impl Drop for D { fn drop(&mut self) {} }
fn b01(c: bool) { let a; let b; if c { a = D(1); b = D(2); } else { a = D(3); b = D(4); } }
fn b02(c: bool) { let a; let b; if c { a = String::new(); b = 1; } else { a = String::new(); b = 2; } }
fn b03(c: bool) { let a; let b; let d = D(3); if c { a = 1; b = 2; } else { a = 3; b = 4; } }
fn b04(c: bool) { let a; let b; if c { a = D(1); b = 2; } else { a = D(3); b = 4; } }
fn b05(c: bool) { let a; let b; if c { a = 1; b = D(2); } else { a = 3; b = D(4); } }
fn b06(c: bool) { let a; let d = D(3); let b; if c { a = D(1); b = 2; } else { a = D(3); b = 4; } }
fn b07(c: bool) { let a; let b; let e; if c { e = 1; a = 1; b = 2; } else { e = 2; a = 3; b = 4; } }
fn b08(c: bool) { let a; let b: u8; if c { a = 1; b = 2; } else { a = 3; b = 4; } }
fn b09(c: bool) { let mut z = 1; let a; let b; if c { z = 2; a = String::from("x"); b = vec![1]; } else { a = String::from("y"); b = vec![2]; } }
fn b10(c: bool) { let a; let b; match c { true => { a = D(1); b = D(2); } false => { a = D(3); b = D(4); } } }

struct E { d: D, n: u8 }
fn d(n: u8) -> D { D(n) }
fn c01(c: bool) { let a; let b; if c { a = D(1); b = D(2); } else { a = D(3); b = D(4); } }
fn c02(c: bool) { let a; let b; if c { a = d(1); b = d(2); } else { a = d(3); b = d(4); } }
fn c03(c: bool) { let a; let x = D(5); if c { a = d(1); } else { a = d(3); } }
fn c04(c: bool) { let a; let x = D(5); let b; if c { a = d(1); b = d(2); } else { a = d(3); b = d(4); } }
fn c05(c: bool) { let a; let b; if c { a = E { d: D(1), n: 1 }; b = d(2); } else { a = E { d: D(1), n: 1 }; b = d(4); } }
fn c06(c: bool) { let a; let x = D(5); let b; if c { a = 1; b = d(2); } else { a = 2; b = d(4); } }
fn c07(c: bool) -> D { let mut k = true; let a; let b; if c { k = false; if k { return d(9); } a = d(1); b = d(2); } else { let r = 2; a = d(3); b = d(4); } println!("{}", k); a }
fn c08(c: bool) { let mut k = true; let a; let b; if c { k = false; a = d(1); b = d(2); } else { a = d(3); b = d(4); } println!("{}", k); }
fn c09(c: bool) { let a; let b; if c { if c { return; } let y = &c; a = d(1); b = d(2); } else { a = d(3); b = d(4); } }
fn c10(c: bool) { let a; let b; if c { a = d(1); b = d(2); } else { let r = 2; a = d(3); b = d(4); } }

struct F { n: u8 }
impl Drop for F { fn drop(&mut self) {} }
struct G(String);
impl Drop for G { fn drop(&mut self) {} }
fn d01() { let a; let x = D(5); a = D(1); }
fn d02() { let a; let x = S; a = S; }
fn d03() { let a; let x = D(5); a = S; }
fn d04() { let a; let x = S; a = D(1); }
fn d05() { let a; let x = F { n: 1 }; a = F { n: 1 }; }
fn d06() { let a; let x = G(String::new()); a = G(String::new()); }
fn d07(c: bool) { let a; let x = S; if c { a = S; } else { a = S; } }
fn d08(c: bool) { let a; let x = G(String::new()); if c { a = G(String::new()); } else { a = G(String::new()); } }
