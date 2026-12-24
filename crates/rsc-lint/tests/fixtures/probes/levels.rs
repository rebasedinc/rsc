//! The level of another rule at a place decides a report or its edit.
#![warn(clippy::bool_comparison, clippy::implicit_return, clippy::len_without_is_empty, clippy::len_zero)]
#![warn(clippy::must_use_unit, clippy::needless_return)]
#![allow(unused)] #![warn(unreachable_pub)]
pub struct A1;
#[allow(clippy::len_without_is_empty)]
impl A1 { pub fn len(&self) -> usize { 1 } }
#[allow(clippy::len_without_is_empty)]
pub struct A2;
impl A2 { pub fn len(&self) -> usize { 1 } }
pub struct A3;
impl A3 { #[allow(clippy::len_without_is_empty)] pub fn len(&self) -> usize { 1 } }
pub struct A4;
impl A4 { pub fn len(&self) -> usize { 1 } }
#[allow(clippy::implicit_return)] fn b01() -> u8 { return 1; }
fn b02() -> u8 { return 1; }
#[expect(clippy::len_zero)] fn c01(s: &str) -> bool { s.len() == 0 }
fn c02(s: &str) -> bool { #[allow(clippy::len_zero)] { s.len() == 0 } }
fn c03(s: &str) -> bool { s.len() == 0 }
#[allow(clippy::all)] mod d { fn d01(a: bool) -> bool { a == true } #[warn(clippy::bool_comparison)] fn d02(a: bool) -> bool { a == true } }
#[allow(clippy::style)] mod e { fn e01(s: &str) -> bool { s.len() == 0 } fn e02(a: bool) -> bool { a == true } }
#[cfg_attr(all(), allow(clippy::len_zero))] fn f01(s: &str) -> bool { s.len() == 0 }
#[cfg_attr(any(), allow(clippy::len_zero))] fn f02(s: &str) -> bool { s.len() == 0 }
mod g { pub fn g01() {} #[allow(unreachable_pub)] pub fn g02() {} #[expect(unreachable_pub)] pub fn g03() {} }
#[allow(unreachable_pub)] mod h { pub fn h01() {} #[warn(unreachable_pub)] pub fn h02() {} }
#[allow(warnings)] mod i { pub fn i01() {} }
#[allow(unused, clippy::all)] mod j { pub fn j01() {} }
#[cfg_attr(all(), allow(unreachable_pub))] mod k { pub fn k01() {} }
#[cfg_attr(any(), allow(unreachable_pub))] mod l { pub fn l01() {} }
mod m { #![allow(r#unreachable_pub)] pub fn m01() {} }
