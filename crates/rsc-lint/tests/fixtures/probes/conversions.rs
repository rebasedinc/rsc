//! `bool_to_int_with_if` names the integer type of its place, or gives no edit.
#![allow(unused)]
#![warn(clippy::bool_to_int_with_if)]
pub struct S { n: u16 }
pub fn a01(a: bool) -> u8 { if a { 1 } else { 0 } }
pub fn a02(a: bool) -> i64 { let x: i64 = if a { 1 } else { 0 }; x }
pub fn a03(a: bool) { let _ = if a { 1 } else { 0 }; }
pub fn a04(a: bool, v: &mut Vec<u16>) { v.push(if a { 1 } else { 0 }); }
pub fn a05(a: bool, b: bool) -> u32 { (if a { 1 } else { 0 }) + (if b { 1 } else { 0 }) }
pub fn a06(a: bool) -> [u8; 2] { [if a { 1 } else { 0 }, 2] }
pub fn a07(a: bool) -> Option<u8> { Some(if a { 1 } else { 0 }) }
pub fn a08(a: bool) -> S { S { n: if a { 1 } else { 0 } } }
pub fn a09(a: bool, n: &mut u64) { *n += if a { 1 } else { 0 }; }
pub fn a10(a: bool) { let x = if a { 1 } else { 0 }; let y: u8 = x; }
pub fn a11(a: bool) { std::process::exit(if a { 1 } else { 0 }) }
pub fn a12(a: bool) { println!("{}", if a { 1 } else { 0 }); }
pub fn a13(a: bool, b: bool) -> u16 { if a { 7 } else if b { 1 } else { 0 } }
pub fn a14(a: u8) -> usize { if a > 3 { 1 } else { 0 } }
pub fn a15(a: bool) -> usize { let x = if !a { 1 } else { 0 }; [5usize, 6][x] }
