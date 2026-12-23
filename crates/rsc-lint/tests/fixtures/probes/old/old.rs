//! The version of `clippy.toml` holds for the crate, and `#[clippy::msrv]` replaces it at an item.
#![warn(clippy::manual_bits, clippy::manual_strip, clippy::match_like_matches_macro, clippy::question_mark)]
#![warn(clippy::uninlined_format_args, clippy::unnecessary_map_or)]
#![allow(unused)]
fn a01(a: u8) { println!("{}", a); }
#[clippy::msrv = "1.58"] fn a02(a: u8) { println!("{}", a); }
fn b01() -> usize { std::mem::size_of::<u32>() * 8 }
#[clippy::msrv = "1.53"] fn b02() -> usize { std::mem::size_of::<u32>() * 8 }
fn c01(s: &str) -> &str { if s.starts_with("ab") { &s[2..] } else { s } }
#[clippy::msrv = "1.44"] fn c02(s: &str) -> &str { if s.starts_with("ab") { &s[2..] } else { s } }
fn d01(o: Option<u8>) -> bool { match o { Some(1) => true, _ => false } }
#[clippy::msrv = "1.41"] fn d02(o: Option<u8>) -> bool { match o { Some(1) => true, _ => false } }
fn e01(o: Option<u8>) -> bool { o.map_or(false, |n| n > 1) }
#[clippy::msrv = "1.70"] fn e02(o: Option<u8>) -> bool { o.map_or(false, |n| n > 1) }
fn f01(o: Option<u8>) -> Option<u8> { let a = match o { Some(a) => a, None => return None }; Some(a + 1) }
