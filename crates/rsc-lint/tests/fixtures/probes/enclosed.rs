//! The range of an expression includes the parentheses around it.
//! The driver checks `and_then` for `manual_filter` only when a rule of the same pass is on, here `bind_instead_of_map`.
#![allow(unused)]
#![warn(clippy::bool_to_int_with_if, clippy::if_not_else, clippy::ifs_as_logical_ops, clippy::if_then_some_else_none, clippy::needless_bool, clippy::option_if_let_else, clippy::match_bool, clippy::manual_map, clippy::manual_unwrap_or, clippy::question_mark, clippy::match_like_matches_macro, clippy::implicit_saturating_sub, clippy::manual_filter, clippy::manual_range_contains, clippy::needless_match, clippy::match_as_ref, clippy::manual_ok_err, clippy::bind_instead_of_map)]
pub fn a01(a: bool, n: u32) -> u32 { (if a { 1 } else { 0 }) + n }
pub fn a02(a: bool, n: u32) -> u32 { (if !a { 2 } else { 3 }) + n }
pub fn a03(a: bool, b: bool, c: bool) -> bool { (if a { b } else { false }) == c }
pub fn a04(a: bool) -> bool { (if a { Some(1) } else { None }).is_some() }
pub fn a05(a: bool, b: bool) -> bool { (if a { true } else { false }) == b }
pub fn a06(a: Option<u8>) -> u8 { (if let Some(x) = a { x } else { 0 }) + 1 }
pub fn a07(a: Option<u8>) -> u8 { (match a { Some(x) => x, None => 0 }) + 1 }
pub fn a08(a: Option<u8>) -> bool { (if let Some(x) = a { Some(x + 1) } else { None }).is_some() }
pub fn a09(a: Option<u8>, b: bool) -> bool { (if let Some(_) = a { true } else { false }) == b }
pub fn a10(a: Option<u8>, b: bool) -> bool { (if let Some(1) = a { true } else { false }) == b }
pub fn a11(a: u8, b: u8) -> u8 { (if a > b { a - b } else { 0 }) + 1 }
pub fn a12(a: u8, b: bool) -> bool { (a >= 1 && a < 5) == b }
pub fn a13(a: bool) -> u8 { (match a { true => 1, false => 2 }) + 1 }
pub fn a14(a: bool, b: bool) -> bool { let x = (if a { b } else { false }); x }
pub fn a15(a: bool) -> bool { let x = (if a { true } else { false }); x }
pub fn a16(a: Option<u8>) -> Option<u8> { let x = (match a { Some(x) => Some(x + 1), None => None }); x }
pub fn a17(a: Option<u8>) -> bool { (match a { Some(1) => true, _ => false }) == true }
pub fn a18(a: Option<u8>) -> bool { (match a { Some(x) => Some(x), None => None }).is_some() }
pub fn a19(a: Option<u8>) -> bool { (if let Some(x) = a { Some(x) } else { None }).is_some() }
pub fn a20(a: Option<String>) -> bool { (match a { Some(ref x) => Some(x), None => None }).is_some() }
pub fn a21(a: Option<u8>) -> bool { (match a { Some(x) => if x > 1 { Some(x) } else { None }, None => None }).is_some() }
pub fn a22(a: Result<u8, u8>) -> bool { (match a { Ok(x) => Some(x), Err(_) => None }).is_some() }
pub fn a23(a: Option<u8>) -> bool { (a.and_then(|x| if x > 1 { Some(x) } else { None })).is_some() }
