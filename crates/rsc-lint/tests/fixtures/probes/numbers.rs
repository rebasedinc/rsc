//! Number rules: the type of the operand, a constant context and a macro decide the report.
#![warn(clippy::bool_comparison, clippy::implicit_saturating_sub, clippy::legacy_numeric_constants)]
#![warn(clippy::manual_abs_diff, clippy::manual_bits, clippy::manual_is_finite, clippy::manual_is_infinite)]
#![warn(clippy::manual_is_multiple_of, clippy::manual_isolate_lowest_one, clippy::manual_range_contains)]
#![warn(clippy::manual_rem_euclid, clippy::panicking_overflow_checks)]
#![allow(unused, clippy::eq_op)]
use std::ops::{Add, BitAnd, Neg, Rem, Sub};
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub struct Own(u8);
impl Add for Own { type Output = Own; fn add(self, o: Own) -> Own { o } }
impl Sub for Own { type Output = Own; fn sub(self, o: Own) -> Own { o } }
impl Rem for Own { type Output = u8; fn rem(self, _: Own) -> u8 { 0 } }
const X: f64 = 1.0;
fn a01(a: Own, b: Own) -> Own { if a > b { a - b } else { b - a } }
fn a02(a: u8, b: u8) -> u8 { if a > b { a - b } else { b - a } }
fn a03(a: i32, b: i32) -> i32 { if a > b { a - b } else { b - a } }
fn a04(a: i32, b: i32) -> u32 { (if a > b { a - b } else { b - a }) as u32 }
fn a05(a: u8, b: u8, c: u8) -> u8 { if a > b { a - b } else { c - a } }
fn a06(a: f32, b: f32) -> f32 { if a > b { a - b } else { b - a } }
fn b01(a: i32, b: i32) -> bool { a % b == 0 }
fn b02(a: u32, b: u32) -> bool { a % b == 0 }
fn b03(a: Own, b: Own) -> bool { a % b == 0 }
fn b04(a: u64) -> bool { a % 4 != 0 }
fn c01(a: i32) -> i32 { ((a % 4) + 4) % 4 }
fn c02(a: u32) -> u32 { ((a % 4) + 4) % 4 }
fn c03() -> i32 { ((5 % 4) + 4) % 4 }
fn c04() { let a = 5; let _ = ((a % 4) + 4) % 4; }
fn c05(a: i32) -> i32 { ((a % 4) + 5) % 4 }
fn d01(mut a: i64) { if a > 0 { a -= 1; } }
fn d02(mut a: u64) { if a > 0 { a -= 1; } }
fn d03(mut a: u64, b: bool) { if b { a = 2; } else if a > 0 { a -= 1; } }
fn d04(a: u64, b: u64) -> u64 { if a >= b { a - b } else { 0 } }
fn e01() -> bool { const { X != f64::INFINITY && X != f64::NEG_INFINITY } }
fn e02(x: f64) -> bool { x == f64::INFINITY || x == f64::NEG_INFINITY }
fn e03() -> bool { X == f64::INFINITY || X == f64::NEG_INFINITY }
fn f01(x: i32) -> bool { x >= 8 && x < 34 }
fn f02(x: Own, y: Own) -> bool { x >= y && x < y }
fn f03(x: i32) -> bool { x >= 8 || x < 34 }
fn f04(x: i32) -> bool { x < 8 || x >= 34 }
fn f05(x: u32, y: u32) -> bool { x >= y && x < 34 }
fn g01() -> u32 { std::u32::MAX }
fn g02() -> u32 { u32::MAX + u32::max_value() }
fn g03() -> f32 { std::f32::EPSILON }
fn h01(i: i32, j: i32) -> bool { i + j < i }
fn h02(i: u32, j: u32) -> bool { i + j < i }
fn i01() -> usize { size_of::<i8>() * 8 }
fn i02<T>() -> usize { size_of::<T>() * 8 }
fn j01(x: u32) -> u32 { x & x.wrapping_neg() }
fn j02<T: Copy + BitAnd<Output = T> + Neg<Output = T>>(x: T) -> T { x & -x }
fn j03(x: i32) -> i32 { x & -x }
fn k01(a: bool) -> bool { cfg!(debug_assertions) == true || a == true }
