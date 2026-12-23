//! Comparisons with empty values, `None`, booleans and lengths, and the text of their edits.
#![warn(clippy::len_zero, clippy::comparison_to_empty, clippy::partialeq_to_none, clippy::bool_comparison, clippy::needless_bool, clippy::needless_bool_assign, clippy::manual_assert, clippy::if_not_else)]
#![allow(unused)]
use std::collections::HashMap;
use std::cell::RefCell;
struct S { set: bool, name: String, v: Option<u8>, r: RefCell<bool> }
impl S { fn has(&self) -> bool { self.set } fn opt(&self) -> Option<u8> { self.v } fn text(&self) -> &str { &self.name } }
struct A;
impl std::ops::Not for A { type Output = bool; fn not(self) -> bool { true } }
fn a01(a: bool, b: bool, c: bool) -> bool { (a || b) == true && c }
fn a02(a: bool, b: bool, c: bool) -> bool { (a && b) == true || c }
fn a03(a: bool, b: bool) -> bool { (a || b) == false }
fn a04(a: u8, b: u8) -> bool { (a < b) == false }
fn a05(a: f64, b: f64) -> bool { (a < b) == false }
fn a06(a: bool) -> bool { !(a == true) }
fn a07(a: bool) -> bool { (!a) == false }
fn a08(a: bool) -> bool { !a == false }
fn a09(s: &S) -> bool { s.has() == false }
fn a10(s: &S) -> bool { s.set != true }
fn a11(s: &S) -> bool { true != s.set }
fn a12(a: bool, b: bool) -> bool { a < b }
fn a13(a: bool, b: u8, c: u8) -> bool { a > (b == c) }
fn a14(a: bool, b: bool, c: bool) -> bool { (a && b) < c }
fn a15(a: &bool, b: &bool) -> bool { a < b }
fn a16(a: bool) -> bool { a == { true } }
fn a17(a: &bool) -> bool { *a == true }
fn a18(a: bool) { while a == true {} }
fn a19(a: Option<bool>) -> bool { a.unwrap() == false }
fn b01(s: &str) -> bool { s == "" }
fn b02(s: &str) -> bool { s.trim() == "" }
fn b03(s: &S) -> bool { s.name == "" }
fn b04(s: &S) -> bool { s.text() == "" }
fn b05(s: &str) -> bool { s > "" }
fn b06(s: &str) -> bool { "" < s }
fn b07(s: &str) -> bool { s >= "" }
fn b08(s: &str) -> bool { s < "" }
fn b09(v: &Vec<u8>) -> bool { *v == [] }
fn b10(v: &[u8]) -> bool { v == [] }
fn b11(v: &[u8]) -> bool { v.to_vec() == [] }
fn b12(s: &&str) -> bool { *s == "" }
fn b13(s: Box<String>) -> bool { *s == "" }
fn b14(s: String) -> bool { (s.eq("")) }
fn b15(s: String) -> bool { (s == "") }
fn b16(s: Option<&str>) -> bool { if let Some("") = s { true } else { false } }
fn b17(s: &str) -> bool { match s { "" => true, _ => false } }
fn b18(s: &str) { while let "" = s {} }
fn b19(s: &str) { let "" = s else { return }; }
fn b20(s: &str) -> bool { s == r"" }
fn b21(m: HashMap<u8, u8>) -> bool { m.len() == (0) }
fn b22(s: &str) -> bool { s.len() == 0x0 }
fn b23(s: &str) -> bool { "" == s && true }
fn c01(v: Option<u8>) -> bool { v == None }
fn c02(v: &Option<u8>) -> bool { *v == None }
fn c03(v: &Option<u8>) -> bool { v == &None }
fn c04(s: &S) -> bool { s.v != None }
fn c05(s: &S) -> bool { (s.opt() == None) }
fn c06(s: &S) -> bool { !(s.opt() == None) }
fn c07(v: Vec<u8>) -> bool { v.first() == None }
fn c08(v: Vec<u8>) -> bool { None == v.iter().next() }
fn c09(v: Option<u8>) -> bool { v == Option::None }
fn c10(v: Option<u8>) -> bool { v == None::<u8> }
fn c11(v: Option<u8>) -> bool { v > None }
fn c12(v: Option<u8>, w: Option<u8>) -> bool { v.or(w) == None }
fn c13(v: Box<Option<u8>>) -> bool { *v == None }
fn d01(a: bool, b: bool) -> bool { if a || b { false } else { true } }
fn d02(a: bool, b: bool) -> u8 { g(if a || b { true } else { false }) }
fn g(a: bool) -> u8 { a as u8 }
fn d03(a: bool, b: bool) -> bool { (if a || b { true } else { false }) && b }
fn d04(a: bool, b: bool) -> bool { let x = (if a || b { true } else { false }); x }
fn d05(a: u8, b: u8) -> bool { if a < b { false } else { true } }
fn d06(a: f64, b: f64) -> bool { if a < b { false } else { true } }
fn d07(a: bool) -> bool { if a { return true } else { return false } }
fn d08(a: bool) -> bool { if a { { true } } else { false } }
fn d09(a: bool) -> bool { if a { true } else { true } }
fn d10(a: bool) -> bool { if a { return false; } else { false } }
fn d11(a: bool, b: bool) -> bool { if a { b } else if b { return true; } else { return false; } }
fn d12(a: bool) -> impl Fn(bool) -> bool { move |x| if x && a { true } else { false } }
fn d13(a: bool) -> [bool; 1] { [if a { true } else { false }] }
fn d14(a: bool) -> S { S { set: if a { false } else { true }, name: String::new(), v: None, r: RefCell::new(a) } }
fn d15(a: u8) -> bool { match a { 0 => if a == 1 { true } else { false }, _ => false } }
fn d16(a: bool, b: bool) -> bool { if a && b { return true; } false }
fn d17(a: bool, b: bool) -> bool { if a { if b { return true; } false } else { true } }
fn d18(a: u8, b: bool) -> bool { match a { 0 => { if b { return false; } true } _ => b } }
fn d19(a: bool) -> Option<bool> { if a { return Some(true); } Some(false) }
fn d20(a: bool) -> Result<bool, ()> { if a { return Ok(false); } Ok(true) }
fn d21(a: u8, b: u8) -> bool { if a <= b { return false } true }
struct W(bool);
fn d22(a: bool) -> W { if a { return W(true); } W(false) }
fn d23(a: bool) -> bool { let x = { if a { return true; } false }; x }
fn d24(a: bool) -> bool { if a { return true; }; false }
fn e01(a: bool) { let mut x = false; if a { x = true; } else { x = false; } }
fn e02(a: bool, b: bool) { let mut x = false; if a || b { x = false } else { x = true } }
fn e03(a: u8, b: u8) { let mut x = false; if a > b { x = false; } else { x = true; } }
fn e04(a: bool, s: &mut S) { if a { s.set = true; } else { s.set = false; } }
fn e05(a: bool, s: &mut S) { if a { s.set = true; } else { s.set = true; } }
fn e06(a: bool, mut v: Vec<bool>, i: usize) { if a { v[i] = true; } else { v[i] = false; } }
fn e07(a: bool, b: bool) { let mut x = false; if a { g(b); } else if b { x = true; } else { x = false; } }
fn f01(a: bool) { if a { panic!("x") } }
fn f02(a: bool) { if !a { panic!("x {a}"); } }
fn f03(a: u8, b: u8) { if a < b { panic!("x"); } }
fn f04(a: f64, b: f64) { if a < b { panic!("x"); } }
fn f05(a: bool, b: bool) { if a { g(b); } else if b { panic!("x"); } }
fn f06(a: bool, b: bool) { if a && b { panic!(); } }
fn f07(a: u8, b: u8) { if a == b { panic!("x"); } }

fn z01(x: &[u8]) -> bool { x.len() == 0usize }
fn z02(x: &[u8]) -> bool { x.len() == 0x0 }
fn z03(x: &[u8]) -> bool { 1_usize <= x.len() }
fn z04(x: &[u8]) -> bool { x.len() > 0_0 }
fn z05(x: &[u8]) -> bool { x.len() == 0b0 }
fn z06(x: &[u8]) -> bool { const Z: usize = 0; x.len() == Z }
