//! Forms of the rules of the pinned `operators` pass that a crate must turn on by name.
#![warn(clippy::arithmetic_side_effects, clippy::float_arithmetic, clippy::float_cmp_const, clippy::integer_division)]
#![warn(clippy::integer_division_remainder_used, clippy::modulo_arithmetic)]
#![allow(unused, arithmetic_overflow, unconditional_panic)]

use std::num::{NonZeroU32, NonZeroU8, Saturating, Wrapping};
use std::ops::{Add, AddAssign, Neg, Shl};
use std::time::{Duration, Instant};

const ONE: i32 = 1;
const HALF: f32 = 0.5;
const PAIR: [f32; 2] = [0.5, 1.5];
const NOTHING: f32 = 0.0;
macro_rules! sum { ($a:expr, $b:expr) => { $a + $b }; }
#[derive(Clone, Copy, PartialEq)]
struct Meters(f64);
impl Add for Meters { type Output = Self; fn add(self, o: Self) -> Self { Self(self.0 + o.0) } }
impl AddAssign for Meters { fn add_assign(&mut self, o: Self) { self.0 += o.0; } }
impl Neg for Meters { type Output = Self; fn neg(self) -> Self { Self(-self.0) } }
struct Held { n: u32, f: f32, s: String }
impl Held {
    const MOST: u32 = 8;
    fn a01(&mut self) { self.n += 1; self.n = self.n + Self::MOST; self.f *= 2.0; }
    fn a02(&self) -> u32 { self.n - 1 + self.n * 2 }
    fn a03(&mut self) { self.s += "a"; self.s = self.s.clone() + "b"; }
}
fn b01(a: i32, b: i32) -> i32 { a + b }
fn b02(a: i32) -> i32 { a + 1 }
fn b03(a: i32) -> i32 { a + 0 }
fn b04(a: i32) -> i32 { a * 1 + 0 * a }
fn b05(a: i32) -> i32 { a / 2 + a % 2 }
fn b06(a: i32) -> i32 { a / 0 }
fn b07(a: i32, b: i32) -> i32 { a / b }
fn b08(a: i32) -> i32 { -a }
fn b09() -> i32 { -1 + 2 * 3 - -ONE }
fn b10(a: i32) -> i32 { a << 1 | a >> 2 & 3 ^ 4 }
fn b11(a: f32, b: f32) -> f32 { a + b * 2.0 }
fn b12(a: u8) -> u32 { u32::from(a) + 1000 + (a as u32 + 1000) }
fn b13(a: u8) -> u64 { 1000_u64 + u64::from(a) }
fn b14(a: u32) -> u64 { u64::from(a) * 2 + u64::MAX }
fn b15(a: Wrapping<u32>) -> Wrapping<u32> { a + Wrapping(1) }
fn b16(a: Saturating<u32>) -> Saturating<u32> { a * a / a }
fn b17(a: u32, b: NonZeroU32) -> u32 { a / b + a % b + (b.get() - 1) }
fn b18(a: Duration, b: Duration) -> Duration { a + b * 2 }
fn b19(a: Instant) -> Duration { a - a }
fn b20(a: Meters, b: Meters) -> Meters { a + b }
fn b21(a: Meters) -> Meters { -a }
fn b22(mut a: i32, b: i32) { a += b; a -= 1; a *= 2; a /= b; a %= 3; a <<= 1; a += 0; }
fn b23(a: &i32, b: &i32) -> i32 { a + b + *a + 1 }
fn b24(a: i32) -> i32 { let b = 5; b + 1; a + b }
fn b25(a: i32, b: i32) -> i32 { a.wrapping_div(b) + a.wrapping_div(2) + a.wrapping_rem(b) }
fn b26(a: u32, b: u32) -> u32 { a.saturating_div(b); a.saturating_div(5); a.wrapping_add(b); a.checked_add(b).unwrap() }
fn b27(a: u32, b: u32) -> u32 { a.add(b); a.add(1); 1u32.add(b) }
fn b28(s: String, t: &str) -> String { s + t + "a" + &t.to_owned() }
fn b29(a: usize, v: &[u8]) -> u8 { v[a + 1] + v[0] }
fn b30(a: u32) -> u32 { sum!(a, 1) + sum!(1, 2) }
fn b31(a: u32) -> [u8; 1 + 2] { const B: u32 = 1 + 2; static C: u32 = B * 2; [0; 1 + 2] }
fn b32<T: Add<Output = T>>(a: T, b: T) -> T { a + b }
fn b33(a: Option<u32>) -> u32 { a.map(|x| x + 1).unwrap_or(1) + 1 }
fn b34(a: i32) -> i32 { if a > 1 { a - 1 } else { a + ONE } }
fn b35(a: i128) -> i128 { (a + 1) * 2 - (3 + 4) }
fn b36(v: &[u32]) -> usize { v.len() - 1 + v.len() * 2 }
fn b37(a: u32) -> u32 { (a & 0xff) + (a % 16) + (a >> 28) }
fn b38(a: i32) -> i32 { a.abs() + a.pow(2) + i32::from(1u8) }
const B39: u32 = 5 * 3 + 1;
static B40: f32 = 1.0 / 3.0;
fn c01(a: f32) -> f32 { -a }
fn c02(a: f32) -> f32 { (a + 1.0) * 2.0 }
fn c03(mut a: f32) { a += 1.0; a *= a; a = a - 1.0; }
fn c04(a: &f64, b: f64) -> f64 { a * b + a }
fn c05(a: f32) -> f32 { (a + 1.0).sqrt() + a.mul_add(1.0, 2.0) }
fn c06(a: f32) -> bool { a + 1.0 > 2.0 && a > -1.0 }
fn c07(a: u32) -> f32 { a as f32 / 2.0 }
fn c08() -> f32 { const D: f32 = 1.0 + 2.0; 1.0 + 2.0 }
fn d01(a: f32) -> bool { a == HALF || HALF == a || a != HALF }
fn d02(a: f32) -> bool { a == NOTHING || a == f32::INFINITY || a == f32::MAX || a == 0.5 || a == HALF + 1.0 }
fn d03(a: [f32; 2]) -> bool { a == PAIR || a[0] == PAIR[0] || PAIR == PAIR }
fn d04(a: f32) { assert_eq!(a, HALF); assert_ne!(a, HALF, "x"); assert_eq!(a, 0.5); }
fn d05(a: f64) -> bool { a == std::f64::consts::PI || a == f64::EPSILON || a > std::f64::consts::PI }
fn e01(a: u32, b: u32) -> u32 { a / b + a % b + a / 2 }
fn e02(mut a: u32, b: &u32) -> u32 { a /= 2; a %= 3; a / b + a % b + a / *b }
fn e03(a: u32, b: NonZeroU32) -> u32 { a / b + a % b }
fn e04(a: f32, d: Duration, w: Wrapping<u32>) -> f32 { let _ = (d / 2, w / w); a / 2.0 }
fn e05(a: usize) -> usize { (a / 2) as usize + usize::MAX / 2 + 5 / 2 }
fn f01(a: i32, b: i32) -> i32 { a % b + a % 2 + a % -2 + 5 % 3 + -5 % 3 + 5 % -3 }
fn f02(a: u32, b: u32) -> u32 { a % b + a % 2 }
fn f03(a: f32) -> f32 { a % 2.0 + 1.5 % -2.0 + -1.5 % 2.0 }
fn f04(a: i32) -> bool { a % 2 == 0 || a % 2 != 0 || a % 2 == 1 || 0 == a % 2 || a % 2 > 0 }
fn f05(mut a: i64, b: &i64) -> i64 { a %= 5; a % b + b % a + *b % 3 }
fn f06(a: i32) -> i32 { a % ONE + ONE % a + ONE % ONE }
fn f07(a: i32) -> i32 { a.rem_euclid(2) + (a - 1) % 2 + (a as i64 % 2) as i32 + (a as u32 % 2) as i32 }
fn main() {}
