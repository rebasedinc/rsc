//! The version of an item: `#[clippy::msrv]` covers the item, its closures and its blocks.
#![warn(clippy::manual_bits, clippy::manual_clamp, clippy::manual_is_multiple_of, clippy::manual_strip)]
#![warn(clippy::ptr_eq, clippy::uninlined_format_args, clippy::use_self)]
#![allow(unused)]
#[clippy::msrv = "1.52"] fn a01() -> usize { size_of::<u32>() * 8 }
#[clippy::msrv = "1.53"] fn a02() -> usize { size_of::<u32>() * 8 }
#[clippy::msrv = "1.89"] fn b01(a: u32) -> bool { a % 4 == 0 }
#[clippy::msrv = "1.90"] fn b02(a: u32) -> bool { a % 4 == 0 }
#[clippy::msrv = "1.44"] fn c01(s: &str) -> &str { if s.starts_with("ab") { &s[2..] } else { s } }
#[clippy::msrv = "1.45"] fn c02(s: &str) -> &str { if s.starts_with("ab") { &s[2..] } else { s } }
#[clippy::msrv = "1.57"] fn d01(a: u8) { println!("{}", a); }
#[clippy::msrv = "1.58"] fn d02(a: u8) { println!("{}", a); }
#[clippy::msrv = "1.57"]
mod e {
    fn e01(a: u8) { println!("{}", a); }
    #[clippy::msrv = "1.58"] fn e02(a: u8) { println!("{}", a); }
    fn e03(a: u8) { let c = || println!("{}", a); }
}
struct F;
impl F {
    #[clippy::msrv = "1.57"] fn f01(&self, a: u8) { println!("{}", a); }
    fn f02(&self, a: u8) { println!("{}", a); }
}
fn g01(a: u8) { #[clippy::msrv = "1.57"] fn g02(a: u8) { println!("{}", a); } println!("{}", a); }
