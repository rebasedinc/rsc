//! Methods of nonzero integers, overflow checks and infinite floats.
#![warn(clippy::needless_nonzero_get, clippy::panicking_overflow_checks, clippy::manual_is_finite, clippy::manual_is_infinite)]
#![allow(unused)]
use std::num::{NonZero, NonZeroI32, NonZeroU32, NonZeroU8, NonZeroUsize};
use std::rc::Rc;
fn a01(a: u32, b: u32) -> bool { a + b < a }
fn a02(a: u32, b: u32) -> bool { (a + b) < a }
fn a03(a: u32) -> bool { a + 1 < a }
fn a04(a: u32) -> bool { a - 1 > a }
fn a05(a: i32, b: i32) -> bool { a + b < a }
fn a06(a: u32, b: u32) -> bool { (a < a - b) }
fn a07(a: u32, b: u32, c: u32) -> bool { a + b < (a) && c > 1 }
fn a08(a: usize, b: &usize) -> bool { a + b < a }
fn a09(a: usize, b: &usize) -> bool { a + *b < a }
struct S { x: u64, y: i64 }
impl S {
    fn a10(&self, n: u64) -> bool { self.x + n < self.x }
    fn a11(&self, n: i64) -> bool { self.y + n < self.y }
    fn a12(&self, n: u64) -> bool { if self.x > self.x + n { return true; } false }
}
fn a13(v: &[u8], n: usize) -> bool { v.len() + n < v.len() }
fn a14(v: &[u8], n: usize) -> bool { v[0] + 1 < v[0] && n > 0 }
fn a15(a: u8, b: u8) -> bool { fn inner(a: u8, b: u8) -> bool { a + b < b } inner(a, b) }
fn a16(a: u32) -> bool { let f = |b: u32| a + b < a; f(1) }
fn a17(a: std::num::Wrapping<u32>, b: std::num::Wrapping<u32>) -> bool { a + b < a }
fn a18(a: f64, b: f64) -> bool { a + b < a }
fn a19<T: std::ops::Add<Output = T> + PartialOrd + Copy>(a: T, b: T) -> bool { a + b < a }
fn a20(a: u32, b: u32) -> bool { a + b <= a }
fn a21(a: u32) -> bool { 1 + a < 1 }
fn b01(n: NonZeroU8) -> u32 { n.get().leading_zeros() }
fn b02(n: NonZeroUsize) -> u32 { n.get().trailing_zeros() }
fn b03(n: NonZeroI32) -> u32 { n.get().leading_zeros() }
fn b04(n: Option<NonZeroU32>) -> u32 { n.unwrap().get().ilog2() }
fn b05(n: &NonZero<u64>) -> bool { n.get().is_power_of_two() }
fn b06(n: &&NonZero<u64>) -> bool { n.get().is_power_of_two() }
fn b07(n: Rc<NonZero<u64>>) -> bool { n.get().is_power_of_two() }
fn b08(n: Box<NonZero<u64>>) -> bool { n.get().is_power_of_two() }
fn b09(n: NonZeroI32) -> bool { n.get().is_negative() }
fn b10(n: NonZeroI32) -> u32 { n.get().unsigned_abs().leading_zeros() }
fn b11(n: NonZeroU32) -> u32 { (n.get()).leading_zeros() }
fn b12(n: NonZeroU32) -> u32 { n /* c */ .get().leading_zeros() }
fn b13(n: NonZeroU32) -> u32 { n
    .get()
    .leading_zeros() }
struct H { n: NonZeroU32, v: Vec<NonZeroU32> }
impl H {
    fn b14(&self) -> u32 { self.n.get().leading_zeros() }
    fn b15(&self) -> u32 { self.v[0].get().leading_zeros() }
    fn b16(&self) -> u32 { self.v.iter().map(|x| x.get().leading_zeros()).sum() }
    fn b17(&self, a: u32) -> u32 { a / self.n.get() }
    fn b18(&self, a: u32) -> u32 { (a + 1) / self.n.get() }
    fn b19(&self, a: &u32) -> u32 { a / self.n.get() }
    fn b20(&self, a: &u32) -> u32 { *a / self.n.get() }
}
fn b21(n: NonZeroU32) -> u32 { 100 / n.get() }
fn b22(n: NonZeroU32) -> u32 { 100 % (n.get()) }
fn b23(n: &NonZeroU32) -> u32 { 100 % n.get() }
fn b24(n: NonZeroI32) -> i32 { 100 % n.get() }
fn b25(n: NonZeroU32, mut a: u32) -> u32 { a /= n.get(); a %= n.get(); a -= n.get(); a }
const fn b26(n: NonZeroU32, a: u32) -> u32 { a / n.get() }
const fn b27(n: NonZeroU32) -> u32 { n.get().trailing_zeros() }
fn b28() -> u32 { NonZero::new(5u32).unwrap().get().leading_zeros() }
fn b29() -> u32 { NonZeroU32::new(5).unwrap().get().leading_zeros() }
fn b30() -> u32 { NonZero::<u16>::new(5).unwrap().get().leading_zeros() }
fn b31() -> u32 { std::num::NonZeroU32::new(5).unwrap().get().leading_zeros() }
fn b32() -> u32 { let n = NonZeroU32::MIN; n.get().leading_zeros() }
fn b33(n: NonZeroU32) -> u32 { let f = move || n.get().ilog10(); f() }
fn b34(n: std::cell::Cell<u32>) -> u32 { n.get().leading_zeros() }
fn b35(a: u64, n: NonZeroU32) -> u64 { a / u64::from(n.get()) }
fn b36(a: &mut u32, n: NonZeroU32) { *a /= n.get(); }
fn b37(n: NonZeroU32) -> u32 { n.get().count_ones() + n.get().count_zeros() }
fn b38(n: NonZeroU32) -> u32 { let x = const { NonZeroU32::new(3).unwrap().get().ilog2() + 100 / NonZeroU32::new(3).unwrap().get() }; x + n.get() }

fn f01(x: f32) -> bool { x == f32::INFINITY || x == f32::NEG_INFINITY }
fn f02(x: f32) -> bool { x != f32::INFINITY && x != f32::NEG_INFINITY }
fn f03(x: f64) -> bool { x == f64::NEG_INFINITY || x == f64::INFINITY }
fn f04(x: f64) -> bool { f64::NEG_INFINITY == x || x == f64::INFINITY }
fn f05(x: f64) -> bool { f64::NEG_INFINITY != x && f64::INFINITY != x }
fn f06(x: f64) -> bool { x == std::f64::INFINITY || x == std::f64::NEG_INFINITY }
fn f07(x: f64) -> bool { x == -f64::INFINITY || x == f64::INFINITY }
fn f08(x: f64) -> bool { (x == f64::NEG_INFINITY) || (x == f64::INFINITY) }
fn f09(x: f64) -> bool { ((x) == f64::NEG_INFINITY || x == f64::INFINITY) }
fn f10(x: f64, y: f64) -> bool { x == f64::NEG_INFINITY || y == f64::INFINITY }
struct F { x: f64 }
impl F { fn f11(&self) -> bool { self.x == f64::NEG_INFINITY || self.x == f64::INFINITY } }
fn f12(x: f64) -> bool { x == f64::INFINITY || x == f64::INFINITY }
fn f13(x: f64) -> bool { x == f64::INFINITY && x == f64::NEG_INFINITY }
fn f14(x: f64) -> bool { x != f64::INFINITY || x != f64::NEG_INFINITY }
const X: f64 = 1.0;
fn f15() -> bool { X == f64::INFINITY || X == f64::NEG_INFINITY }
fn f16(x: f64) -> bool { const I: f64 = f64::INFINITY; x == I || x == f64::NEG_INFINITY }
const fn f17(x: f64) -> bool { x == f64::INFINITY || x == f64::NEG_INFINITY }
fn f18(x: f64, c: bool) -> bool { c && x != f64::INFINITY && x != f64::NEG_INFINITY }
fn f19(x: f64, c: bool) -> bool { c || (x == f64::INFINITY || x == f64::NEG_INFINITY) }
fn f20(v: &[f64]) -> bool { v.iter().any(|&x| x == f64::INFINITY || x == f64::NEG_INFINITY) }
fn f21(v: &[f64]) -> bool { v.iter().all(|x| *x != f64::INFINITY && *x != f64::NEG_INFINITY) }
fn f22(x: f64) -> bool { !(x == f64::INFINITY || x == f64::NEG_INFINITY) }
fn f23(x: f64) -> bool { x == core::f64::INFINITY || x == core::f64::NEG_INFINITY }
trait T { const INFINITY: f64; const NEG_INFINITY: f64; fn f24(x: f64) -> bool { x == Self::INFINITY || x == Self::NEG_INFINITY } }
fn f25(x: f32) { if x == f32::INFINITY || x == f32::NEG_INFINITY {} assert!(x != f32::INFINITY && x != f32::NEG_INFINITY); }
fn f26(x: f32) -> bool { fn b(x: f32) -> bool { x == f32::INFINITY || x == f32::NEG_INFINITY } b(x) }
