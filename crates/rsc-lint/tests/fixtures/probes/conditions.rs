//! A block in the head of an `if` or `match`, with temporaries that the block drops.
#![warn(clippy::blocks_in_conditions)]
#![allow(unused)]
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Mutex;
struct S; impl S { fn b(&self) -> bool { true } fn n(self) -> bool { true } }
struct D; impl D { fn b(&self) -> bool { true } fn n(self) -> bool { true } } impl Drop for D { fn drop(&mut self) {} }
fn mk() -> D { D } fn set() -> HashSet<u8> { HashSet::new() } fn v() -> Vec<u8> { Vec::new() } fn i() -> u8 { 1 }
fn a01() { if { S.b() } { println!(); } }
fn a02() { if { D.b() } { println!(); } }
fn a03() { if { D.n() } { println!(); } }
fn a04() { if { mk().b() } { println!(); } }
fn a05() { if { mk().n() } { println!(); } }
fn a06() { if { set().is_empty() } { println!(); } }
fn a07() { if { v().is_empty() } { println!(); } }
fn a08(m: &Mutex<bool>) { if { *m.lock().unwrap() } { println!(); } }
fn a09(m: &RefCell<Vec<u8>>) { if { m.borrow().is_empty() } { println!(); } }
fn a10(a: bool, b: bool) { if { a && b } { println!(); } }
fn a11(a: u8) { if { a == i() } { println!(); } }
fn a12(a: u8) { if { let x = a; x == 1 } { println!(); } }
fn a13(a: u8) { if { println!(); a == 1 } { println!(); } }
fn a14(a: u8) -> u8 { if { let x = a; x == 1 } { 1 } else if { let x = a; x == 2 } { 2 } else { 3 } }
fn a15(a: u8) -> u8 { let z = if { let x = a; x == 1 } { 1 } else { 3 }; z }
fn a16(a: u8) { match { let x = a; x } { 1 => println!(), _ => {} } }
fn a17(a: u8) { match { a } { 1 => println!(), _ => {} } }
fn a18(a: u8) { if ({ a == 1 }) { println!(); } }
fn a19(a: u8) { if { println!() ; true } { println!(); } }
fn a20(a: u8) { if { matches!(a, 1) } { println!(); } }
fn a21(a: &[u8]) { if { a.iter().any(|x| { return *x == 1; }) } { println!(); } }
fn a22(a: Option<u8>) { if { a.is_some() } { println!(); } }
fn a23(a: Option<String>) { if { a.clone().is_some() } { println!(); } }
fn a24(a: &str) { if { a.trim().is_empty() } { println!(); } }
fn a25(a: &str) { if { a.to_string().is_empty() } { println!(); } }
fn a26(a: &str) { if { a.to_string() == "a" } { println!(); } }
fn a27(a: &str) { while { a.is_empty() } { println!(); } }
fn a28(a: u8) { if { let x = a;
        x == 1
    } {
        println!();
    }
}
fn a29(a: u8) {
    let f = |x: u8| if { x == 1 } { 2 } else { 3 };
    if {
        a
            == 1
    } {
        println!();
    }
}
