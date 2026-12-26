//! Attributes: their spelling, their reasons, their levels and the versions that accept them.
#![warn(clippy::allow_attributes, clippy::allow_attributes_without_reason, clippy::blanket_clippy_restriction_lints)]
#![warn(clippy::deprecated_attributes_without_note, clippy::deprecated_attributes_without_since)]
#![warn(clippy::deprecated_cfg_attr, clippy::deprecated_clippy_cfg_attr, clippy::deprecated_semver)]
#![warn(clippy::duplicated_attributes, clippy::ignore_without_reason, clippy::inline_always)]
#![warn(clippy::mixed_attributes_style, clippy::non_minimal_cfg, clippy::repr_packed_without_abi)]
#![warn(clippy::should_panic_without_expect, clippy::unnecessary_clippy_cfg, clippy::useless_attribute)]
#![allow(dead_code, unused_imports, reason = "comparison")]
#[warn(clippy::restriction)]
struct Restricted;
#[allow(clippy::restriction, reason = "control")]
struct Accepted;

#[cfg_attr(rustfmt, rustfmt_skip)]
pub fn formatted() {}
#[cfg(feature = "cargo-clippy")]
pub fn legacy() {}
#[cfg_attr(clippy, warn(clippy::unwrap_used))]
pub fn modern() {}
#[cfg_attr(clippy, /* retain */ warn(clippy::expect_used))]
pub fn documented() {}
#[cfg(all(target_pointer_width = "64"))]
pub fn single() {}
#[cfg(all(target_pointer_width = "64", not(windows)))]
pub fn pair() {}
#[cfg_attr(any(), allow(unused))]
fn dormant() {}

#[allow(dead_code)]
fn missing() {}
#[expect(dead_code)]
fn expected() {}
#[allow(clippy::allow_attributes, reason = "control")]
fn quiet() {}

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

#[ignore]
#[should_panic]
fn ignored() { panic!("example") }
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

#[cfg_attr(all(), expect(dead_code))]
fn conditional() {}
#[/* documented */ allow(dead_code)]
fn commented() {}
#[/* scoped */ allow(clippy::restriction)]
#[allow(dead_code)]
fn scoped() {}

// The lint attributes of one item count together. Two fields of a struct expression are two owners.
pub struct Pair { a: u8, b: u8 }
pub fn owners() -> Pair {
    Pair {
        #[allow(deprecated)]
        a: 1,
        #[allow(deprecated)]
        b: 2,
    }
}
#[cfg_attr(miri, allow(deprecated))]
#[cfg_attr(target_os = "none", allow(deprecated))]
pub fn conditions() {}

// The version of an item decides which attributes it can use.
#[clippy::msrv = "1.29"]
#[cfg_attr(rustfmt, rustfmt_skip)]
pub fn before_tools() {}
#[clippy::msrv = "1.30"]
#[cfg_attr(rustfmt, rustfmt_skip)]
pub fn with_tools() {}
#[clippy::msrv = "1.80"]
#[allow(dead_code)]
fn before_reasons() {}
#[clippy::msrv = "1.81"]
#[allow(dead_code)]
fn with_reasons() {}
#[clippy::msrv = "1.73"]
#[repr(packed)]
pub struct BeforeRepr(u32);
#[clippy::msrv = "1.74"]
#[repr(packed)]
pub struct WithRepr(u32);

#[cfg(any(not(test), false))]
pub fn literal_false() {}
#[cfg(any(not(test), r#false))]
pub fn named_false() {}
#[cfg(not(all(test, true)))]
pub fn literal_true() {}

#[allow(unused_imports)]
#[macro_use]
extern crate alloc;
#[allow(unused_imports)]
extern crate core as base;

macro_rules! emitted { () => { #[allow(dead_code)] fn from_macro() {} } }
emitted!();
macro_rules! forwarded { ($($t:tt)*) => { $($t)* } }
forwarded! {
    #[allow(dead_code)] fn from_call() {}
    #[/*x*/allow(dead_code)] fn from_commented_call() {}
}

#[warn(clippy::arbitrary_source_item_ordering)]
mod ordered {
    fn first() {}
    #[allow(clippy::arbitrary_source_item_ordering, reason = "decides on the fields alone")]
    struct Second { b: u8, a: u8 }
    enum Third { B, #[allow(clippy::arbitrary_source_item_ordering, reason = "decides nothing")] A }
}
mod unordered {
    fn first() {}
    #[warn(clippy::arbitrary_source_item_ordering)]
    struct Second { b: u8, a: u8 }
}
