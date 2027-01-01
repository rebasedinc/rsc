//! The types, the operations on the value and its use decide the report for a cast.
#![warn(clippy::cast_abs_to_unsigned, clippy::cast_lossless, clippy::cast_possible_truncation, clippy::ptr_as_ptr, clippy::borrow_as_ptr, clippy::cast_slice_from_raw_parts, clippy::cast_slice_different_sizes)]
#![warn(clippy::cast_possible_wrap, clippy::cast_precision_loss, clippy::cast_sign_loss, clippy::ptr_cast_constness, clippy::ref_as_ptr, clippy::cast_ptr_alignment, clippy::fn_to_numeric_cast, clippy::fn_to_numeric_cast_with_truncation, clippy::fn_to_numeric_cast_any)]
#![allow(unused, unused_unsafe, function_casts_as_integer)]
use std::ffi::c_int;
type Small = u8;
#[cfg(not(target_os = "none"))]
type Gated = u8;
#[cfg(target_os = "none")]
type Gated = u16;
const LIMIT: u64 = 15;
trait Held<T> { type Out; }
impl Held<u8> for u8 { type Out = u32; }
fn a01(x: u64) -> u32 { x as u32 }
fn a02(x: usize) -> u32 { x as u32 }
fn a03(x: usize) -> u8 { x as u8 }
fn a04(x: u64) -> usize { x as usize }
fn a05(x: u32) -> usize { x as usize }
fn a06(x: f64) -> i32 { x as i32 }
fn a07(x: f64) -> f32 { x as f32 }
fn a08(x: f32) -> u64 { x as u64 }
fn a09(x: u64) -> Small { (x + 1) as Small }
fn a10(x: u64) -> u8 { (x & 0xff) as u8 }
fn a11(x: u64) -> u8 { (x & LIMIT) as u8 }
fn a12(x: u64) -> u8 { (x >> 56) as u8 }
fn a13(x: u64) -> u8 { (x >> 48) as u8 }
fn a14(x: u64) -> u8 { (x % 200) as u8 }
fn a15(x: u32) -> u16 { (x / 65536) as u16 }
fn a16(x: i32) -> i16 { (x / 65536) as i16 }
fn a17(x: u64) -> u8 { x.min(9) as u8 }
fn a18(x: i64) -> i8 { x.min(9) as i8 }
fn a19(x: i64) -> u8 { x.clamp(0, 99) as u8 }
fn a20(x: i64) -> i8 { x.signum() as i8 }
fn a21(x: u64) -> u8 { let y = x & 7; y as u8 }
fn a22(x: u64) -> u8 { let mut y = x & 7; y += x; y as u8 }
fn a23(x: u64) -> u8 { let y = { let z = x; z & 7 }; y as u8 }
fn a24(x: u64) -> u8 { let y = unsafe { x & 7 }; y as u8 }
fn a25(x: u64) -> u8 { x as _ }
const fn a26(x: u64) -> u8 { x as u8 }
fn a27() -> [u8; 3u64 as usize] { [0; 3u64 as usize] }
fn a28(x: u16) -> Gated { x as Gated }
fn a29(x: u64) -> u8 { (x as u16 & 7) as u8 }
fn a30(x: u64) -> u8 { -(x as i64) as u8 }
fn a31(x: u64) -> u8 { x.wrapping_add(1) as u8 }
fn a32(x: usize) -> u16 { (x & 1) as u16 }
fn a33(x: u64) -> usize { (x & 1) as usize }
fn a34(x: u128) -> u64 { (x >> 64) as u64 }
fn a35(x: u64) -> u8 { x as u32 as u8 }
fn b01(x: u32) -> i32 { x as i32 }
fn b02(x: usize) -> isize { x as isize }
fn b03(x: usize) -> i64 { x as i64 }
fn b04(x: usize) -> i32 { x as i32 }
fn b05(x: u32) -> isize { x as isize }
fn b06(x: u8) -> isize { x as isize }
fn b07(x: usize) -> i16 { x as i16 }
fn b08(x: u16) -> isize { x as isize }
fn b09(x: u32) -> c_int { x as c_int }
fn b10(x: u64) -> i32 { (x + 1) as i32 }
fn b11(x: usize) -> i128 { x as i128 }
fn b12(x: u128) -> isize { x as isize }
fn b13(x: usize) -> i8 { x as i8 }
fn b14(x: u32) -> i32 { (x + 1) as i32 }
fn c01(x: i32) -> f32 { x as f32 }
fn c02(x: i32) -> f64 { x as f64 }
fn c03(x: u64) -> f64 { x as f64 }
fn c04(x: usize) -> f64 { x as f64 }
fn c05(x: u16) -> f32 { x as f32 }
fn c06(x: usize) -> f32 { x as f32 }
fn c07(x: u128) -> f32 { x as f32 }
fn d01(x: i32) -> u32 { x as u32 }
fn d02(x: i32) -> u64 { x as u64 }
fn d03(x: i32) -> u32 { x.pow(2) as u32 }
fn d04(x: i32) -> u32 { x.pow(3) as u32 }
fn d05(x: i32) -> u32 { (x * 2) as u32 }
fn d06() -> u32 { (-1i32) as u32 }
fn d07(x: i32) -> u32 { x.rem_euclid(4) as u32 }
fn d08(x: i32) -> u32 { x.checked_abs().unwrap() as u32 }
fn d09(x: i32) -> u32 { x.checked_pow(2).expect("small") as u32 }
fn d10(x: i32) -> u32 { x.checked_pow(2).unwrap() as u32 }
fn d11(x: i32) -> u32 { (x.pow(2) * 3) as u32 }
fn d12(x: i32) -> u32 { (x.pow(2) + 3) as u32 }
fn d13(x: i32) -> u32 { (x.pow(2) + x) as u32 }
fn d14(x: i32) -> u32 { (x.pow(2) % -3) as u32 }
fn d15(x: i32) -> u32 { (-2 * -3 * x.pow(2)) as u32 }
fn d16(x: i32) -> u32 { (-2 * x.pow(2)) as u32 }
fn d17(x: f32) -> u8 { x as u8 }
fn d18(x: i8) -> usize { x as usize }
fn d19() -> u32 { let x = 7i32; x as u32 }
fn d20(x: isize) -> usize { x as usize }
fn e01(x: i32) -> u32 { x.abs() as u32 }
fn e02(x: i32) -> u64 { x.abs() as u64 }
fn e03(x: i32) -> u32 { (x - 1).abs() as u32 }
fn e04(x: isize) -> usize { x.abs() as usize }
fn e05(x: i64) -> usize { (x.abs()) as usize }
fn f01(x: u8) -> u32 { x as u32 }
fn f02(x: i8) -> i64 { (x + 1) as i64 }
fn f03(x: bool) -> u8 { x as u8 }
fn f04(x: bool) -> usize { !x as usize }
fn f05(x: f32) -> f64 { x as f64 }
fn f06(x: u8) -> u32 { x as _ }
fn f07(x: u8) -> f32 { x as f32 }
const fn f08(x: u8) -> u32 { x as u32 }
fn f09() -> f64 { 1 as f64 }
fn f10() -> f64 { 0 as f64 }
fn f11() -> f64 { 0x10 as f64 }
fn f12() -> f32 { -3 as f32 }
fn f13() -> f32 { 16777216 as f32 }
fn f14(x: u8) -> c_int { x as c_int }
fn f15(x: u8) -> u32 { x as <u8 as Held<u8>>::Out }
fn f16(x: char) -> u32 { x as u32 }
fn f17(x: u8) -> u64 { let c = |x: u8| x as u64; c(x) }
fn f18(x: i8) -> u32 { (x as i16).pow(2) as u32 }
static F19: u32 = 1u8 as u32;
macro_rules! small { ($e:expr) => { $e as u8 } }
fn g01(x: u64) -> u8 { small!(x) }
fn g02(x: [u64; 2]) -> u8 { x[0] as u8 }
fn g03(x: &u64) -> u8 { *x as u8 }
fn g04(x: u64) -> u8 { (if x > 1 { x } else { 2 }) as u8 }
const WIDE: u64 = u8::MAX as u64;
const PAIR: (i32, u8) = (7, 1);
fn h01(x: u64) -> u8 { (x & WIDE) as u8 }
fn h02(x: u64) -> u8 { (x >> (WIDE - 200)) as u8 }
fn h03() -> u32 { PAIR.0 as u32 }
fn h04() -> u64 { f64::MAX_EXP as u64 }
fn h05() -> usize { i32::max_value() as usize }
fn h06(x: &i64) -> [usize; 2] { [(-*x) as usize, (*x) as usize] }
macro_rules! low { ($e:expr) => { $e & 3 } }
fn h07(x: u64) -> u8 { low!(x) as u8 }
macro_rules! word { ($($i:item)*) => { $(#[cfg(not(target_os = "none"))] $i)* } }
word! { type Word = u64; }
fn h08(x: u8) -> Word { x as Word }
fn i01(p: *const u32) -> *const u8 { p as *const u8 }
fn i02(p: *mut *mut u8) -> *mut u16 { unsafe { *p as *mut u16 } }
fn i03(p: *const [u8; 4]) -> *const [u8] { p as *const [u8] }
fn i04(p: *const u8) -> *mut u8 { p as *mut u8 }
fn i05(p: *mut u32) -> *const u32 { p as *const u32 }
fn i06(p: *const u8) -> *mut u16 { p as *mut u16 }
fn i07(p: *const u32) -> *const u8 { p as *const _ }
fn i08(p: *mut u32) -> *mut u16 { p as _ }
fn i09() -> *mut u16 { core::ptr::null_mut::<u32>() as *mut u16 }
fn i10() -> *mut u32 { std::ptr::null::<u32>() as *mut u32 }
fn i11() -> *const u32 { std::ptr::null_mut::<u32>().cast_const() }
fn i12(p: *mut &()) -> *const &'static () { p as _ }
#[clippy::msrv = "1.37"]
fn i13(p: *const u8) -> *const u32 { p as *const u32 }
#[clippy::msrv = "1.64"]
fn i14(p: *mut u16) -> *const u16 { p as *const u16 }
fn i15<'a>(p: *mut std::fmt::Arguments<'a>) -> *const std::fmt::Arguments<'a> { p as _ }
fn j01(x: &u8) -> *const u8 { x as *const u8 }
fn j02(x: &mut u32) -> *mut u32 { x as *mut _ }
fn j03(x: u8, mut a: [u8;4]) {
    let _ = &x as *const u8;
    let p: *mut u8 = &mut a[0];
    let _ = &String::new() as *const String;
    let _ = (&a[1] as *const u8).wrapping_add(1);
}
#[clippy::msrv = "1.75"]
fn j04(x: u32) { let _ = &x as *const u32; }
fn k01(p: *const u8) -> *const u32 { p.cast::<u32>() }
fn k02(p: *const ()) -> *const u32 { p as *const u32 }
unsafe fn k03(p: *mut u8) {
    unsafe { (p as *mut u32).write_unaligned(1); }
    unsafe { std::ptr::read_unaligned(p as *const u32); }
}
fn l01(p: *const u8, q: *mut u8, n: usize) {
    use std::slice::from_raw_parts as parts;
    let _ = unsafe { parts(p, n) } as *const [u8];
    let _ = unsafe { core::slice::from_raw_parts_mut(q, 1) as *mut [u8] };
    let _: *const [u8] = unsafe { std::slice::from_raw_parts(p, n) };
}
fn l02(p: *const [u16], q: *mut [u8]) {
    let _ = p as *const [u32];
    let _ = p as *const [u32] as *const [i16];
    let _ = q as *mut [u16] as *mut [u32];
}
#[clippy::msrv = "1.41"]
fn l03(p: *const u8) { let _ = unsafe { std::slice::from_raw_parts(p, 1) } as *const [u8]; }
fn l04() {
    fn from_raw_parts(_: *const u8, _: usize) -> &'static [u8] { &[] }
    let _ = from_raw_parts(std::ptr::null(), 0) as *const [u8];
}
fn m01() -> u8 { 1 }
fn m02(x: u8) -> u8 { x }
// Compare the function item, a function pointer and the result of a call.
fn m03() {
    let _ = m01 as usize;
    let _ = m01 as i8;
    let _ = m01 as u128;
    let _ = m01 as fn() -> u8;
    let _ = m02 as usize;
    let _ = m02(2) as usize;
}
// A comment leaves the borrow in place. Report it without removing the comment.
fn commented(x: u8) {
    let _: *const u8 = & /* keep */ x;
    let _ = & /* keep */ x as *const u8;
}
// The shift leaves eight bits. An additional bit would change the answer.
fn narrow(x: u64) -> u8 { (x >> (WIDE - 199)) as u8 }
// The captured expression can already fit. The call can also disable the rule.
fn masked(x: u64) -> u8 { small!(x & 255) }
#[allow(clippy::cast_possible_truncation)]
fn allowed(x: u32) -> u8 { small!(x) }
