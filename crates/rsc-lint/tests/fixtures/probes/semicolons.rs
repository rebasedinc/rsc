//! A semicolon after a block without a value, with temporaries of the last statement.
#![warn(clippy::unnecessary_semicolon)]
#![allow(unused)]
use std::cell::RefCell;
use std::sync::Mutex;
fn i() -> u8 { 1 }
fn a01(a: u8) { if a == 1 { println!(); }; }
fn a02(a: u8) { if a == 1 { println!(); }; println!(); }
fn a03(a: u8) { match a { 1 => println!(), _ => {} }; }
fn a04(a: u8) -> u8 { if a == 1 { return 2; }; 3 }
fn a05(a: u8) { if a == 1 { 5 } else { 6 }; }
fn a06(m: &Mutex<u8>) { if *m.lock().unwrap() == 1 { println!(); }; }
fn a07(m: &Mutex<u8>) { if *m.lock().unwrap() == 1 { println!(); }; println!(); }
fn a08(m: &RefCell<Vec<u8>>) { match m.borrow().len() { 1 => println!(), _ => {} }; }
fn a09(a: &[u8]) { if a.iter().any(|x| *x == 1) { println!(); }; }
fn a10(a: Option<&str>) { if let Some(a) = a { println!("{a}"); }; }
fn a11(a: u8) { let f = || { if a == 1 { println!(); }; }; f(); }
fn a12(mut a: u8) { while a == 1 { a += 1; if a == 2 { break; }; } }
fn a13(a: u8) { loop { if a == 2 { return; }; } }
fn a14(a: u8) { if a == 2 { return; }; }
fn a15(a: u8) { if a == 2 { return; } else { panic!(); }; }
fn a16(a: u8) { #[allow(unused)] if a == 2 { println!(); }; println!(); }
fn a17(a: u8) { { if a == 2 { println!(); }; } println!(); }
fn a18(a: u8) { if a == 2 { println!(); };; println!(); }
fn a19(a: u8) { unsafe { if a == 2 { println!(); }; } println!(); }
fn a20(a: Vec<String>) { if a.iter().map(|s| s.trim()).any(|s| s.is_empty()) { println!(); }; }
fn a21(a: Vec<String>) { match a.first() { Some(x) => println!("{x}"), None => () }; }
