//! Rules that read `clippy.toml`.
#![warn(clippy::enum_variant_names, clippy::extra_unused_type_parameters, clippy::module_inception)]
#![warn(clippy::module_name_repetitions, clippy::needless_late_init, clippy::struct_field_names)]
#![warn(clippy::upper_case_acronyms, clippy::wrong_self_convention)]
#![allow(unused)]
pub enum A1 { OneKind, TwoKind }
enum A2 { FooA, FooB }
enum A3 { A3One, A3Two }
struct B1 { one_kind: u8, two_kind: u8 }
struct B2 { foo_a: u8, foo_b: u8 }
struct B3 { a: u8, b: u8 }
mod c1 { mod c1 {} pub mod c2 {} }
pub mod c3 { pub mod c3 {} mod inner {} }
pub mod d1 {
    pub struct D1;
    pub fn d1_one() {}
    pub fn as_d1() {}
    pub fn raw_d1() {}
    pub fn new_d1() {}
}
pub fn e01<T>(a: u8) { cost(); }
fn cost() -> u8 { 1 }
fn f01(c: bool) { let a; let b; if c { a = 1; b = 2; } else { a = 3; b = 4; } }
fn f02(c: bool) { let a; if c { a = 1; } else { a = 3; } }
pub struct FULL;
pub trait G1 { fn to_g(self); fn is_g(self); }
