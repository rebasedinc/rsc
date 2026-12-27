//! Expressions in the arguments of the macros of a crate. The driver reads the code after the expansion and reports only
//! what the source writes. The rules of a macro can write the body, the operation or the binding around an argument.
#![warn(clippy::absolute_paths, clippy::arithmetic_side_effects, clippy::cast_lossless, clippy::float_arithmetic)]
#![warn(clippy::eq_op, clippy::identity_op, clippy::if_not_else, clippy::literal_string_with_formatting_args)]
#![warn(clippy::missing_transmute_annotations, clippy::needless_borrow, clippy::shadow_reuse)]
#![warn(clippy::shadow_unrelated, clippy::single_call_fn, clippy::suboptimal_flops, clippy::uninlined_format_args)]
#![warn(clippy::unnecessary_cast, clippy::use_self, clippy::useless_transmute)]
#![allow(unused, unnecessary_transmutes, clippy::drop_non_drop, clippy::let_and_return, clippy::needless_bool)]
use std::mem;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

macro_rules! same { ($e:expr) => { $e } }
macro_rules! call { ($($p:ident)::+ ( $($e:expr),* )) => { match $($p)::+($(Into::into($e)),*) { 0 => 0, e => e } } }
macro_rules! plain { ($($p:ident)::+ ( $($e:expr),* )) => { $($p)::+($($e),*) } }
macro_rules! twice { ($e:expr) => { { let a: u32 = $e.into(); let b: u64 = $e.into(); } } }
macro_rules! sum { ($a:expr, $b:expr) => { $a + $b } }
macro_rules! constants { ($($n:ident: $t:ty = $e:expr;)*) => { $(const $n: $t = $e;)* } }
macro_rules! functions { ($($n:ident($($p:ident: $t:ty),*) -> $r:ty { $e:expr })*) => { $(fn $n($($p: $t),*) -> $r { $e })* } }
macro_rules! constant { ($n:ident($p:ident: $t:ty) -> $r:ty { $e:expr }) => { const fn $n($p: $t) -> $r { $e } } }
macro_rules! items { ($($i:item)*) => { $(#[inline] $i)* } }
macro_rules! select { ({ $($a:tt)* } { $($b:tt)* }) => { select! { @ $($a)* } #[cfg(any())] select! { @ $($b)* } }; (@ $($t:tt)*) => { $($t)* } }
macro_rules! bind { ($n:ident in $v:expr => $e:expr) => { { let $n = $v; $e } } }
macro_rules! control { ($e:expr, $p:stmt) => { match $e { x => { if x { $p } } } } }
macro_rules! message { ($f:expr, $($a:tt)*) => { text!($f, $($a)*) } }
macro_rules! text { ($f:expr, $($a:tt)*) => { format!($f, $($a)*) } }

fn long(a: u64, b: i64) -> i32 { 0 }
fn text(a: &str) -> i32 { 0 }
fn a01(a: u64, b: i64) -> i32 { plain!(long(a as u64, b as i64)) }
fn a02(a: u32, b: i64) -> i32 { call!(long(a as u32, b as i64)) }
fn a03(a: &String) -> i32 { plain!(text(&a)) + plain!(text(a.as_str())) }
fn a04(a: u8) { twice!(a as u8); twice!((a + 0)); }
fn a05(a: u32, b: u32) -> u32 { sum!(a * b, 1) + same!(a * b) }
fn a06(a: f32, b: f32) -> f32 { sum!(a * b, 1.0) }
fn a07(a: f32, b: f32) -> f32 { same!(a * b) }
fn a08(a: u8) -> u8 { same!(if !(a == 1) { 1 } else { 2 }) }
fn a09(a: u8) -> bool { same!(if !(a == 1) { same!(a == 2) } else if !(a == 3) { false } else { true }) }
constants! { B01: f32 = 1.0 + 2.0; B02: u32 = 1_u8 as u32; B03: fn(u32) -> u32 = |a| a + 1; }
const B04: f32 = same!(1.0 + 2.0);
const B05: fn(u32) -> u32 = same!(|a| a + 1);
static B06: LazyLock<u32> = LazyLock::new(|| "a".len() as u32 + 1);
functions! { b07(a: u8) -> u32 { a as u32 + 1 } b08(a: u32) -> u32 { a + 0 } b09(a: &String) -> i32 { text(&a) } }
constant! { b10(a: u8) -> u32 { a as u32 } }
fn b11() { constants! { A: f32 = 1.0 + 2.0; } const B: f32 = 1.0 + 2.0; }
struct Point { a: u8 }
impl Point {
    items! { fn c01(a: u8) -> Point { Point { a } } }
    functions! { c02(a: u8) -> u8 { Point { a }.a } }
    fn c03(a: u8) -> u8 { same!(Point { a }.a) }
}
fn c04(a: [u8; 4]) -> u32 { select! { { unsafe { mem::transmute(a) } } { 1 } } }
fn c05(a: [u8; 4]) -> u32 { let b = { select! { { unsafe { mem::transmute::<_, u32>(a) } } { 1 } } }; b }
fn c06(a: [u8; 4]) -> u32 { same!(unsafe { mem::transmute(a) }) }
fn c07(a: [u8; 4]) -> Option<u32> { let b: u32 = same!(unsafe { mem::transmute(a) }); Some(unsafe { mem::transmute(a) }) }
fn c08(a: u32) -> Option<u32> { Some(same!(unsafe { mem::transmute(a) })) }
fn d01(a: u8, b: u8) -> u8 { bind!(a in b => { let a = a.max(1); a }) }
fn d02(a: u8, b: u8) -> u8 { let c = bind!(b in a => { let d = b; d }); let b = c; b }
fn d03(a: bool, b: bool) { control!(a, for c in [b] { if !c { return; } else if !b { return; } else { break; } }); }
fn d04(a: u8, b: &str) -> String { message!("found {} with {b}", a + 1) }
fn d05(a: u8, b: &str) -> String { message!("found {} with {}", a, b) }
fn d06(a: u8) -> String { same!(format!("found {}", a)) }
functions! { d07(a: (i32, u32)) -> SystemTime { if a.0 >= 0 { UNIX_EPOCH + Duration::new(a.0 as u64, a.1) } else { UNIX_EPOCH - Duration::new((-(a.0 as i64)) as u64, a.1) } } }
fn once() {}
fn d08() { same!(once()); }
fn often() {}
macro_rules! repeated { () => { often(); often() } }
fn d09() { repeated!(); }
fn d10() -> ::core::fmt::Result { same!(::std::thread::sleep(::std::time::Duration::ZERO)); Ok(()) }
macro_rules! unlike { ($a:ident == $b:ident) => { $a != $b } }
fn d11(a: u8) -> bool { unlike!(a == a) }
