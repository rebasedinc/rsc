#![allow(dead_code, unused_imports, reason = "comparison")]

#[cfg_attr(rustfmt, rustfmt_skip)]
pub fn formatted() {}
#[cfg(feature = "cargo-clippy")]
pub fn legacy() {}
#[cfg_attr(clippy, warn(clippy::unwrap_used))]
pub fn modern() {}
#[cfg_attr(clippy, /* retain */ warn(clippy::expect_used))]
pub fn documented() {}
#[cfg(all(test))]
pub fn testing() {}
#[cfg(all(test, unix))]
pub fn pair() {}
#[cfg_attr(any(), allow(unused))]
fn dormant() {}

#[allow(dead_code)]
fn missing() {}
#[expect(dead_code)]
fn expected() {}
#[allow(clippy::allow_attributes, reason = "control")]
fn quiet() {}
#[warn(clippy::restriction)]
struct Restricted;
#[allow(clippy::restriction, reason = "control")]
struct Accepted;

#[deprecated]
pub fn old() {}
#[deprecated = "use current"]
pub fn previous() {}
#[deprecated(since = "1.2")]
pub fn incomplete() {}
#[deprecated(since = "TBD", note = "not released")]
pub fn pending() {}
#[deprecated(since = "1.2.3-beta.1+build", note = "use current")]
pub fn valid() {}

#[warn(clippy::unwrap_used)]
#[warn(clippy::unwrap_used)]
pub fn duplicate() {}
#[warn(clippy::unwrap_used)]
#[deny(clippy::unwrap_used)]
pub fn distinct() {}
#[doc = "Outer"]
pub mod both {
    #![doc = "Inner"]
}
#[doc = "Outer"]
pub mod separate {
    #![warn(unused)]
}
#[warn(unused_variables)]
use std::fmt;
#[allow(unused_imports, reason = "control")]
use std::io;

#[test]
#[ignore]
#[should_panic]
fn ignored() { panic!("example") }
#[test]
#[ignore = "slow"]
#[should_panic(expected = "example")]
fn explained() { panic!("example") }

#[repr(packed)]
pub struct Packet(pub u32);
#[repr(C, packed)]
pub struct Qualified(pub u32);
#[inline(always)]
pub fn sum(x: u32) -> u32 { x + 1 }
#[inline(always)]
pub fn empty() {}
#[allow(clippy::inline_always, reason = "control")]
#[inline(always)]
pub fn exempt(x: u32) -> u32 { x + 1 }
