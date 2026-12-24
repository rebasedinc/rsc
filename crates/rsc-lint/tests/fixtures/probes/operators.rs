//! Forms of the pinned `operators` pass, but for the rules that a crate must turn on by name.
#![warn(clippy::absurd_extreme_comparisons, clippy::assign_op_pattern, clippy::bad_bit_mask, clippy::cmp_owned)]
#![warn(clippy::decimal_bitwise_operands, clippy::double_comparisons, clippy::duration_subsec, clippy::eq_op)]
#![warn(clippy::erasing_op, clippy::float_cmp, clippy::float_equality_without_abs, clippy::identity_op)]
#![warn(clippy::impossible_comparisons, clippy::ineffective_bit_mask, clippy::invalid_upcast_comparisons)]
#![warn(clippy::manual_div_ceil, clippy::manual_is_multiple_of, clippy::manual_isolate_lowest_one)]
#![warn(clippy::manual_midpoint, clippy::misrefactored_assign_op, clippy::modulo_one, clippy::needless_bitwise_bool)]
#![warn(clippy::new_instead_of_clear, clippy::op_ref, clippy::redundant_comparisons, clippy::self_assignment)]
#![warn(clippy::verbose_bit_mask)]
#![allow(unused, arithmetic_overflow, unconditional_panic, overflowing_literals)]

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::num::{NonZeroU32, Wrapping};
use std::ops::{Add, AddAssign, BitAnd, Mul, Sub};
use std::path::{Path, PathBuf};
use std::time::Duration;

const TOP: u8 = 255;
const NONE: u32 = 0;
const FLAG: u32 = 4;
const HALF: f32 = 0.5;
macro_rules! zero { () => { 0 }; }
macro_rules! same { ($a:expr) => { $a == $a }; }
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
struct Meters(f64);
impl Add for Meters { type Output = Self; fn add(self, o: Self) -> Self { Self(self.0 + o.0) } }
impl AddAssign for Meters { fn add_assign(&mut self, o: Self) { self.0 = self.0 + o.0; } }
impl Mul<u32> for Meters { type Output = Self; fn mul(self, o: u32) -> Self { Self(self.0 * f64::from(o)) } }
impl Mul<Meters> for u32 { type Output = u32; fn mul(self, _: Meters) -> u32 { self } }
#[derive(Clone, PartialEq, Debug)]
struct Name(String);
impl PartialEq<str> for Name { fn eq(&self, o: &str) -> bool { &self.0 == o } }
impl PartialEq<&str> for Name { fn eq(&self, o: &&str) -> bool { self.0 == *o } }
impl From<&str> for Name { fn from(s: &str) -> Self { Self(s.to_owned()) } }
struct Held { n: u32, m: u32, v: Vec<u32>, s: String, f: f32 }
impl Held {
    const MOST: u32 = 8;
    fn a01(&mut self) { self.n = self.n + 1; }
    fn a02(&mut self) { self.v[0] = self.v[0] + self.n; }
    fn a03(&mut self) { self.v = Vec::new(); self.s = String::new(); }
    fn a04(&mut self) { self.n = self.n; self.n = self.m; }
    fn a05(&mut self) { self.n += self.n + 1; }
    fn a06(&self) -> bool { self.n % self.m == 0 && self.n % Self::MOST == 0 }
    fn a07(&self) -> u32 { (self.n + self.m - 1) / self.m + (self.n + 7) / 8 + (self.n + Self::MOST - 1) / Self::MOST }
    fn a08(&self) -> bool { self.n == self.n || self.v[0] == self.v[0] || self.v.len() == self.v.len() }
    fn a09(&self) -> bool { self.n & 7 == 0 && self.n & Self::MOST == 1 && self.v.len() & 3 == 0 }
    fn a10(&self) -> u32 { (self.n + self.m) / 2 + self.n * 1 + (self.n + 0) }
    fn a11(&self) -> bool { self.f == 1.5 || self.f == HALF || self.f != self.n as f32 }
    fn a12(&self) -> bool { self.s.to_string() == "a" || self.s.to_owned() != self.s }
}

fn b01(a: u8) -> bool { a < 0 }
fn b02(a: u8) -> bool { a <= 0 || 0 >= a }
fn b03(a: u8) -> bool { a >= 0 || 0 > a }
fn b04(a: u8) -> bool { a > 255 || a >= 255 || a < 255 || a <= 255 }
fn b05(a: u8) -> bool { a > u8::MAX || u8::MAX <= a || a >= TOP }
fn b06(a: i32) -> bool { a < i32::MIN || a <= -2147483648 || a > i32::MAX }
fn b07(a: bool) -> bool { a > true || a >= true || true < a || a < false || false >= a }
fn b08(a: usize) -> bool { a > usize::MAX || a <= usize::MIN || a >= usize::MAX }
fn b09(v: &[u8]) -> bool { v.len() < 0 || v.len() <= 0 || v.len() >= 0 }
fn b10(a: u32) -> bool { (a as usize) <= 0 || (a as u64) <= 0 || (a as u64) < 0 }
fn b11(a: usize) -> bool { (a as u64) <= 0 || (a as usize) <= 0 || (a as isize) < 0 }
fn b12(a: &u32) -> bool { *a <= 0 || a <= &0 }
fn b13(a: u32) -> bool { a <= NONE || a <= zero!() || a < zero!() }
fn b14(a: u128) -> bool { a >= u128::MAX || a > 340282366920938463463374607431768211455 }
fn b15(a: i8) -> bool { a <= -128 || a >= 127 || a < -128i8 }
fn b16(c: char) -> bool { c <= '\0' || c > char::MAX }
fn b17(a: u32) -> bool { a <= { 0 } || a <= (0) || a <= 0 * 5 || a <= 1 - 1 }

fn c01(x: u32) -> bool { x & 1 == 2 || x & 1 != 2 || 2 == x & 1 }
fn c02(x: u32) -> bool { x | 1 == 0 || x | 1 != 2 || x | 1 == 3 }
fn c03(x: u32) -> bool { x & 0 == 0 || x & 0 != 0 || x & 0 == 1 }
fn c04(x: u32) -> bool { x & 2 == 2 || (x & 1) == 1 }
fn c05(x: u32) -> bool { x & FLAG == 1 || x & NONE == 1 || x | FLAG == 1 }
fn c06(x: u32) -> bool { x & 1 < 2 || x & 1 >= 2 || x | 4 < 4 || x | 4 >= 4 }
fn c07(x: u32) -> bool { x | 1 > 1 || x | 1 > 3 || x | 7 >= 8 || x ^ 1 > 3 || x ^ 4 > 3 }
fn c08(x: u32) -> bool { 3 < x | 1 || 8 <= (x | 7) || (x | 1) < 4 }
fn c09(x: i32) -> bool { x & 1 == 2 || x | 1 > 3 || x & 7 < 9 || x & -1 == 5 }
fn c10(x: u8) -> bool { x & 0xf0 == 0x0f || x & !1 == 1 || x & (1 | 2) == 4 || 1 & x == 2 }
fn c11(x: u64) -> bool { x & 0xffff_ffff_0000_0000 == 1 || x | u64::MAX == 0 }
fn c12(x: u32) -> bool { x & 15 == 0 || x & 0b1111 == 0 || x & 1 == 0 || x & 3 == 0 || x & 5 == 0 }
fn c13(x: u32) -> bool { 0 == x & 15 || (x & 7) == 0 || x & 7 != 0 || (x + 1) & 7 == 0 || x << 1 & 7 == 0 }
fn c14(x: i64) -> bool { x & 7 == 0 || (x as u8) & 7 == 0 || x.abs() & 0xff == 0 || -x & 7 == 0 }
fn c15(x: &u32, y: Wrapping<u32>) -> bool { *x & 7 == 0 || x & 7 == 0 || y.0 & 7 == 0 }
fn c16(x: u32) -> u32 { x & 224 | x & 63 | x & 0xe0 | x & 100u32 | x & 9 | 1000 ^ x }
fn c17(x: u32, mut y: u32) -> u32 { y &= 100; y |= 64; y ^= (99); y &= !99; y &= 99 as u32; y | 0o144 | -1i32 as u32 }

fn d01(mut a: u32, b: u32) { a = a + 1; a = 1 + a; a = a - 1; a = 1 - a; a = a * b; a = a << 1; }
fn d02(mut a: u32, b: u32) { a = a + a; a = a * a; a = a + b + 1; a = (a + b) * 2; a = b + a + 1; }
fn d03(mut a: u32, b: u32) { a = (a + 1); a = (a) + 1; a = a + (1); a = a as u32 + 1; a = a.pow(2) + a; }
fn d04(mut s: String, t: &str) { s = s + "x"; s = s + t; s = s + &t.to_owned(); let c = s.clone(); s = s + &c; }
fn d05(mut m: Meters, n: Meters) { m = m + n; m = n + m; m = m * 2; }
fn d06(v: &mut [u32], i: usize, j: usize) { v[i] = v[i] + v[j]; v[0] = v[0] + 1; v[i] = 1 + v[i]; v[i] = v[j] + 1; }
fn d07(v: &mut Vec<u32>, i: usize) { v[i] = v[i] + v[0]; v[i] = v[i] + 1; }
fn d08(r: &mut u32, b: &u32) { *r = *r + 1; *r = *r + *b; *r = *r + b; *r = b + *r; }
fn d09(mut b: bool, c: bool) { b = b & c; b = b && c; b = c | b; b = b ^ c; }
fn d10(mut w: Wrapping<u32>, mut d: Duration) { w = w + Wrapping(1); d = d + Duration::from_secs(1); d = d * 2; }
fn d11(mut x: f64, y: f64) { x = x / 2.0; x = y * x; x = 1. - x; x = x - y * 2.0; }
fn d12<T: Add<Output = T> + Copy>(mut t: T, u: T) { t = t + u; }
fn d13<T: Add<Output = T> + AddAssign + Copy>(mut t: T, u: T) { t = t + u; }
const fn d14(mut a: u32) -> u32 { a = a + 1; a }
fn d15(mut a: i32) { a = a + if a > 1 { 1 } else { 2 }; a = a + match 1 { 1 => 2, _ => 3 }; a = a + { 1 }; }
fn d16(mut a: u64, b: &[u64]) { a = a + b.iter().map(|a| a + 1).sum::<u64>(); a = a % 7; a = a ^ 7; }
fn e01(mut a: u32) { a += a + 1; a += 1 + a; a -= a - 1; a -= 1 - a; a *= a * a; a *= a * 2; }
fn e02(mut a: u32, b: u32) { a += (a + b); a /= a / 2; a %= a % 5; a &= a & b; a |= b | a; a += a - 1; }
fn e03(mut a: u32, v: &mut [u32]) { a <<= a << 1; v[0] += v[0] + 1; v[0] += v[1] + 1; a += a + a + 1; }
fn e04(mut a: u32, mut b: (u32, u32), v: &mut [u32]) { a = a; b.0 = b.0; b.0 = b.1; v[0] = v[0]; a = (a); }
fn e05(v: &mut [u32], i: usize, r: &mut u32) { v[i] = v[i]; *r = *r; v[i + 1] = v[i + 1]; v[v.len() - 1] = v[v.len() - 1]; }
fn e06(mut a: u32, mut b: u32) { (a, b) = (a, b); (a, b) = (b, a); [a] = [a]; a = { a }; }
fn e07(mut v: Vec<u32>) { v.push(1); v = Vec::new(); v = vec![]; v = Vec::with_capacity(1); v = Vec::default(); }
fn e08() { let mut v; v = vec![1]; v = Vec::new(); let mut s = String::from("a"); s = String::new(); s.push('a'); }
fn e09(v: &mut Vec<u32>, b: &mut Box<Vec<u32>>) { *v = Vec::new(); **b = Vec::new(); *v = vec![0; 0]; *v = vec![0; 1]; }
fn e10(mut m: HashMap<u32, u32>, mut q: VecDeque<u32>, mut b: BTreeMap<u32, u32>) { m = HashMap::new(); q = VecDeque::new(); b = BTreeMap::new(); }
fn e11(mut v: Vec<u64>, mut w: Vec<u32>) { v = Vec::<u64>::new(); (v, w) = (Vec::new(), Vec::new()); w = std::vec::Vec::new(); }
fn e12() { let mut v: Vec<u8>; loop { v = Vec::new(); v.push(1); } }
fn e13() { let mut v = vec![1]; for i in 0..3 { if i > 1 { v = Vec::new(); } v.push(i); } }

fn f01(s: &str, t: String) -> bool { s.to_owned() == t || s.to_string() == t || t == s.to_string() }
fn f02(s: String) -> bool { s == "a".to_string() || "a".to_owned() == s || String::from("a") == s || s != "a".to_owned() }
fn f03(s: &String, c: char) -> bool { *s == c.to_string() || *s == 5.to_string() || c.to_string() == "a" }
fn f04(v: Vec<u8>, w: &[u8]) -> bool { v == w.to_vec() || v == w.to_owned() || w.to_owned() == v }
fn f05(p: &Path, q: PathBuf) -> bool { p.to_owned() == q || q == p.to_path_buf() || PathBuf::from("a") == q }
fn f06(n: Name, s: &str) -> bool { n == Name::from("a") || Name::from(s) == n }
fn f07(s: Cow<'_, str>, t: &str) -> bool { s == t.to_string() || s.to_string() == t || s.into_owned() == t }
fn f08(s: &&str, t: &str) -> bool { s.to_string() == t || s.to_owned() == t || *s == t.to_owned() }
fn f09(a: Option<String>, s: &str) -> bool { a == Some(s.to_string()) || a.unwrap() == s.to_string() }
fn f10(s: &str, t: &str) -> bool { s.to_string() < t.to_string() || s.to_uppercase() == t || s.to_string() == *t }
fn f11(v: &[String], s: &str) -> bool { v.iter().any(|x| *x == s.to_string()) || v.iter().any(|x| x == &s.to_string()) }
fn f12(v: &[String], s: &str) -> bool { v[0] == s.to_string() || v.contains(&s.to_string()) || v[0].as_str() == s.to_string() }

fn g01(a: u32, b: u32) -> bool { a == b || a < b }
fn g02(a: u32, b: u32) -> bool { a < b || a == b }
fn g03(a: u32, b: u32) -> bool { a > b || a == b }
fn g04(a: u32, b: u32) -> bool { a < b || a > b }
fn g05(a: u32, b: u32) -> bool { a <= b && a >= b }
fn g06(a: u32, b: u32) -> bool { a != b && a >= b }
fn g07(a: f32, b: f32) -> bool { a == b || a < b }
fn g08(a: u32, b: u32) -> bool { a == b || b > a }
fn g09(a: u32, b: u32) -> bool { (a < b || a == b) && !(a > b || a < b) }
fn g10(a: &str, b: &str) -> bool { a < b || a > b || a.len() < b.len() || a.len() == b.len() }
fn g11(a: Option<char>, b: Option<char>) -> bool { a < b || a > b }
fn g12<T: Ord>(a: T, b: T) -> bool { a < b || a > b }
fn h01(a: u32) -> bool { a < 3 && a > 8 || a < 3 && a < 5 || a > 3 && a < 8 }
fn h02(a: u32) -> bool { a <= 3 && a >= 3 || a < 3 && a >= 3 || 3 > a && a > 5 || a > 5 && a >= 5 }
fn h03(a: i32) -> bool { a > -1 && a < -5 || a >= 5 && a > 5 || a < 5 && a <= 5 || (a < 5) && (a < 9) }
fn h04(a: f32) -> bool { a < 1.0 && a > 2.0 || a < 1.0 && a < 2.0 || a > 1.0 && a > 0.5 }
fn h05(a: char, s: &str) -> bool { a < 'a' && a > 'b' || a >= 'a' && a <= 'z' || s < "a" && s > "b" }
fn h06(v: &[u8]) -> bool { v.len() < 2 && v.len() > 4 || v.len() > 2 && v.len() > 1 }
fn h07(a: u32) -> bool { a < FLAG && a > 8 || a < 3 && a > FLAG || a > 1 && a < 2 }
fn h08(d: Duration) -> u32 { d.subsec_nanos() / 1_000_000 + d.subsec_nanos() / 1_000 + d.subsec_micros() / 1_000 }
fn h09(d: &Duration) -> u32 { (d.subsec_nanos() / 1_000_000) + d.subsec_nanos() / 1_000_000_000 + d.subsec_micros() / 1000000 }
fn h10(d: Duration) -> f32 { const N: u32 = 1_000_000; (d.subsec_nanos() / N) as f32 + d.as_nanos() as f32 / 1000.0 }
fn h11(d: Duration) -> Duration { d * 0 + d * 1 + d / 1 }

fn i01(a: u32, b: u32) -> bool { a == a || a != a || a < a || a - a == 0 || a / a == 1 || a & a == a || a + a == 2 }
fn i02(a: u32, b: u32) -> bool { (a + b) == (a + b) || a + 1 == a + 1 || a + b == b + a || a == (a) }
fn i03(a: &[u32], i: usize) -> bool { a[i] == a[i] || a[0] == a[1] || a.len() == a.len() || a[i..] == a[i..] }
fn i04(a: bool, b: bool) -> bool { a && a || a & a || (a || b) && (a || b) || !a == !a }
fn i05(a: f32) -> bool { a == a || a != a || a - a == 0.0 }
fn i06(s: &str) -> bool { s == s || s.len() == s.len() || "a" == "a" || 1 == 1 || 1 + 1 == 2 }
fn i07(a: u32) -> bool { same!(a) || zero!() == zero!() || TOP == TOP || a == a as u32 }
fn i08(a: Option<u32>) -> bool { a == a || Some(1) == Some(1) || a.is_some() == a.is_some() || (1, 2) == (1, 2) }
fn i09(a: u32, b: u32) { assert_eq!(a, a); assert_ne!(a, a, "x"); debug_assert_eq!(a + 1, a + 1); assert_eq!(a, b); }
fn i10(a: impl Fn() -> u32) -> bool { a() == a() || { 1 } == { 1 } || [1, 2] == [1, 2] || *&1 == *&1 }
#[test]
fn i11() { let a = 1; assert_eq!(a, a); assert!(a == a); }

fn j01(x: u32) -> u32 { x * 0 + 0 * x + (x & 0) + 0 / x + x * NONE + x * zero!() + x * (1 - 1) }
fn j02(x: u32) -> u32 { x + 0 | 0 + x | x - 0 | x * 1 | 1 * x | x / 1 | x << 0 | x >> 0 | x ^ 0 | (x | 0) }
fn j03(x: u8) -> u8 { x & 255 | x & 0xff | x & u8::MAX | 255 & x | x & 127 | x & !0 | x & TOP }
fn j04(x: i32) -> i32 { x & -1 | -1 & x | 1 << 0 | x % 5 | 3 % 5 | -3 % 5 | 5 % 3 | 1 % -4 }
fn j05(x: u32, y: u32) -> u32 { (x + 0) * 2 + 2 * (0 + x) + (x + y) * 1 + 1 * (x + y) + 0 + (x + y) }
fn j06(x: u32, y: &u32) -> u32 { y + 0 + (0 + y) + (*y + 0) + (&x + 0) + (x + &0) + y * 1 }
fn j07(x: u32) -> u32 { let y = x + 0; let z = 0 + if x > 1 { 1 } else { 2 }; 0 + if x > 1 { 1 } else { 2 } }
fn j08(x: u32) { let _ = if x > 1 { 1 } else { 2 } + 0; let a = [0 + x, x * 1 + 1]; drop((0 + x, 0 + { x })); }
fn j09(x: u32) -> u32 { 0 + { x } + 5; 0 + match x { 1 => 2, _ => 3 } + 5 }
fn j10(x: f32, m: Meters) -> f32 { let _ = m * 0; let _ = 0 * m; let _ = m * 1; x + 0.0 + x * 1.0 + x * 0.0 }
fn j11(x: u64) -> u64 { (x << 31) & 0xffff_ffff | (x + NONE as u64) | x + 0u64 | x << (0) | (x) + 0 }
fn j12(x: usize) -> usize { x * 0 + 1 | (0 + x) as usize | x.pow(2) * 1 | -(x as isize + 0) as usize }
fn j13(x: u32) -> u32 { x % 1 + x % (1) + x % 2 + 5 % 1 + x % zero!() }
fn j14(x: i32) -> i32 { x % 1 + x % -1 + x % 1i32 + x % -2 }
fn j15(x: Wrapping<u32>, y: NonZeroU32) -> u32 { (x + Wrapping(0)).0 + (y.get() + 0) + (x * Wrapping(0)).0 }

fn k01(x: u8) -> bool { x as u32 > 300 || (x as u32) < 256 || x as u32 == 256 || 300 < x as u32 || x as u32 >= 256 }
fn k02(x: u8) -> bool { x as i32 > -1 || (x as i32) < 0 || x as i32 != -1 || x as u32 > 255 || x as u32 > 254 }
fn k03(x: i8) -> bool { x as i32 > 127 || x as i32 >= -128 || (x as i64) < 1000 || x as i32 == 5 }
fn k04(x: u32) -> bool { x as u64 > u32::MAX as u64 || x as u64 > 0xffff_ffff || x as i64 >= 0 || x as usize > 5 }
fn k05(x: u8) -> bool { x as u32 > FLAG || (x as u32) > 1 + 299 || u32::from(x) > 300 || x as f32 > 300.0 }
fn k06(x: bool, c: char) -> bool { x as u32 > 1 || c as u32 > 0x10ffff || c as u64 > 0xffff_ffff }

fn l01(x: u32, y: u32) -> u32 { (x + y - 1) / y + (x + (y - 1)) / y + ((y - 1) + x) / y + (x + 7) / 8 + (7 + x) / 8 }
fn l02(x: u32, y: u32) -> u32 { (x + 6) / 8 + (x + y) / y + (x + y - 2) / y + (x + 8 - 1) / 8 + (x + y - 1) / x }
fn l03(x: i32, y: i32) -> i32 { (x + y - 1) / y + (x + 7) / 8 }
fn l04(x: usize) -> usize { (x * 8 + 7) / 8 + (x as usize + 7) / 8 + ((x + 7) / 8) * 2 + (x + 7) / 8 + (x + 63) / 64 }
fn l05(x: u32) -> u32 { (5 + 7) / x + (33 + x - 1) / x + (33 + (x - 1)) / x + x.next_multiple_of(8) / 8 }
fn l06(x: &[u8], y: &usize) -> usize { (x.len() + 7) / 8 + (x.len() + y - 1) / y + (x.len() + *y - 1) / *y }
fn l07(x: u8) -> usize { (usize::from(x) + 7) / 8 + (x as usize + 7) / 8 }
fn m01(a: u32, b: u32) -> bool { a % b == 0 || a % b != 0 || a % b > 0 || 0 == a % b || 0 < a % b || a % b < 1 }
fn m02(a: u32, b: &u32) -> bool { a % b == 0 || a % *b == 0 || a % 4 == 0 || a % FLAG == 0 || (a % b) == 0 }
fn m03(a: i32, b: i32) -> bool { a % b == 0 }
fn m04(a: u32, b: u32) -> bool { (a + 1) % b == 0 || a % (b + 1) == 0 || a * 2 % b == 0 || !(a % b == 0) }
fn m05(v: &[u8], n: usize) -> bool { v.len() % n == 0 || v.len() % n != 0 || n % v.len() == 0 }
fn m06(v: &[u32], n: u32) -> bool { v.iter().any(|x| x % n == 0) || v.iter().any(|&x| x % n == 0) || v[0] % n == 0 }
fn m07(n: u32) -> bool { let x = 5; let y: u32 = 6; let z = 7u32; x % n == 0 || y % n == 0 || z % n == 0 || 100 % n == 0 }
fn m08(n: u32) -> bool { (0..5).any(|i| i % n == 0) || { let mut k = 0; k += 1; k % n == 0 } || n.pow(2) % n == 0 }
fn m09<const N: usize>(n: usize) -> bool { n % N == 0 || n % size_of::<u32>() == 0 || N % n == 0 }
fn m10(a: u64, b: u32) -> bool { a % u64::from(b) == 0 || a % b as u64 == 0 || a as usize % 8 as usize == 0 }
fn n01(x: u32, y: i32) -> u32 { x & x.wrapping_neg() | (y & -y) as u32 | x.wrapping_neg() & x | x & (x.wrapping_neg()) }
fn n02(x: u32, y: NonZeroU32) -> u32 { x & y.get().wrapping_neg() | y.get() & y.get().wrapping_neg() | (x + 1) & (x + 1).wrapping_neg() }
fn n03(h: &Held, x: &u32) -> u32 { h.n & h.n.wrapping_neg() | *x & x.wrapping_neg() | x & x.wrapping_neg() }
fn o01(a: u32, b: u32) -> u32 { (a + b) / 2 | (a + b) >> 1 | (a + 1) / 2 | (a + b + 1) / 2 | (a + b) / 3 }
fn o02(a: i32, b: i32) -> i32 { (a + b) / 2 | (a + b) >> 1 | (a - b) / 2 | (a + (b * 2)) / 2 }
fn o03(a: f32, b: f32) -> f32 { (a + b) / 2.0 + (a + b) * 0.5 + 0.5 * (a + b) + (a + b) / 2. + (a + b) / 4.0 }
fn o04(a: f64, b: usize) -> f64 { (a + 1.0) / 2.0 + (1.0 + 2.0) / 2.0 + (b as f64 + a) / 2.0 }
fn o05(v: &[usize], a: &u32) -> usize { let (mut l, mut r) = (0, v.len()); while l < r { let m = (l + r) / 2; if v[m] > 1 { r = m } else { l = m + 1 } } l }
fn o06(a: u8, b: u8) -> u8 { ((a as u16 + b as u16) / 2) as u8 + ((u16::from(a) + u16::from(b)) / 2) as u8 }

fn p01(a: bool, b: bool) -> bool { a & !b | a & b | (a | !b) | a & (b == a) | a & f(b) | a ^ !b }
fn f(b: bool) -> bool { b }
fn p02(a: bool, x: u32, s: &str) -> bool { a & (x > 1) | (x > 1) & a | a & s.is_empty() | !a & !a | a & (x as u8 > 1) }
fn q01(a: u32, b: u32) -> bool { &a == &b || &(a + 1) == &b || &a < &b || &a == &5 }
fn q02(a: &str, b: String) -> bool { &b == a || a == &b || &b[..] == a || a == &b[1..] || &*b == a || a == &*b }
fn q03(a: String, b: String) -> bool { &a == &b || &a != &b || &a[..] == &b[..] || a == *&b }
fn q04(a: &Vec<u8>, b: [u8; 2]) -> bool { a == &b || a == &vec![1] || &a[..] == &b || &a[0..1] == &[1] || a == &[1, 2] }
fn q05(a: Meters, b: Meters) -> bool { &a == &b }
fn q06(a: Name, b: &str) -> bool { &a.0 == b || a == *b || &a == b.trim() }
fn q07(a: u32, b: &u32) -> u32 { &a + b + (a + &1) + (&a + &a) + (b + &a) + (&a - b) }
fn q08(v: &[u32], n: u32) -> bool { v.iter().any(|x| x == &n) || v.iter().any(|x| &n == x) || v.iter().filter(|x| **x == n).any(|x| x == &(n + 1)) }
fn q09(a: Option<&u32>, b: u32) -> bool { a == Some(&b) || a.unwrap() == &b || &b != a.unwrap() }
fn r01(a: f32, b: f32) -> bool { a - b < f32::EPSILON || (a - b) < f32::EPSILON || f32::EPSILON > a - b || (a - b).abs() < f32::EPSILON }
fn r02(a: f64, b: f64) -> bool { (a - b) < std::f64::EPSILON || (a + 1.0 - b) < f64::EPSILON || (a + b) < f64::EPSILON || a - b > f64::EPSILON }
fn r03(a: f32, b: f32) -> bool { a == b || a == 0.0 || a == 1.0 || a != b + 1.0 || a == f32::INFINITY || a == f32::MAX || (a - b) == 1.0 }
fn r04(a: &f64, b: [f32; 2], c: [f32; 2]) -> bool { *a == 1.0 || a == &1.0 || b == c || b == [0.0, 0.0] || b[0] == c[0] }
fn r05(a: f32, n: u32) -> bool { a == n as f32 || a.floor() == a || a as f64 == 2.5 || -a == a || a.signum() == -a.signum() }
fn r06(a: f32) -> bool { a == HALF || a == -0.0 || a == 0.1 + 0.2 || a == { 1.5 } || 2.0f32 == a || a == f32::NEG_INFINITY }
fn is_eq(a: f32, b: f32) -> bool { a == b }
fn eq_it(a: f32, b: f32) -> bool { a == b }
fn near_eq(a: f32, b: f32) -> bool { a == b || { let f = |x: f32| x == a; f(b) } }

#[clippy::msrv = "1.72"]
fn s01(a: u32, b: u32) -> bool { a % b == 0 || (a + 7) / 8 == 1 || (a + b) / 2 == 1 || a & a.wrapping_neg() == 1 }
#[clippy::msrv = "1.86"]
fn s02(a: u32, b: u32, c: i32, d: i32) -> bool { a % b == 0 || (a + 7) / 8 == 1 || (a + b) / 2 == 1 || (c + d) / 2 == 1 }
#[clippy::msrv = "1.96"]
fn s03(a: u32, b: u32, c: i32, d: i32) -> bool { a % b == 0 || (c + d) / 2 == 1 || a & a.wrapping_neg() == 1 }
trait Shape {
    const SIDES: u32;
    fn t01(&self) -> bool { Self::SIDES == Self::SIDES || Self::SIDES & 1 == 2 || Self::SIDES % 3 == 0 }
    fn t02(&self, n: u32) -> u32 { (n + Self::SIDES - 1) / Self::SIDES + n * Self::SIDES + n % Self::SIDES }
}
struct Grid<const W: usize, const H: usize>;
impl<const W: usize, const H: usize> Grid<W, H> {
    const SIZE: usize = (W + 7) / 8 * H + 0;
    const EVEN: bool = W % H == 0 && W & 1 == 2;
    fn t03(i: usize) -> bool { i % W == 0 && i / W == i / W && (i + W - 1) / W < 0 }
}
static LIMIT: u32 = 8 * 1 + 0;
fn u01(a: &[u8], n: usize) -> bool { a.len() > 255 || n & 0xFF == n || n >= 0xFFFF || n <= usize::MAX / 512 }
fn u02(n: usize) -> bool { n & 0xFFFF_FFFF_FFFF_FFFF == n || n > usize::MAX || n & usize::MAX == 1 || n < 0 }
fn split<'a, O: Into<Cow<'a, str>>>(text: &str, options: O) -> Vec<String> { vec![] }
fn first<'a, const N: usize>(text: &'a str, sizes: [u8; N]) -> Vec<&'a str> { vec![] }
fn plain<'a, O: Clone>(text: &'a str, options: O) -> Vec<&'a str> { vec![] }
fn u03(a: &str, n: usize) -> bool { let b = split(a, "x"); b.len() % n > 0 || first(a, [1_u8]).len() % n == 0 }
fn u04(a: &str, n: usize) -> bool { let b = plain(a, n); b.len() % n > 0 || plain(a, 1_u8).len() % n == 0 }
fn main() {}
