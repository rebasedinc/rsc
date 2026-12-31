//! Distinguish a constant condition, a comparison, a custom message and a diverging macro.
#![warn(clippy::assertions_on_constants, clippy::bool_assert_comparison, clippy::manual_assert_eq)]
#![warn(clippy::missing_assert_message, clippy::dbg_macro, clippy::panic, clippy::todo, clippy::unimplemented, clippy::unreachable)]
pub fn check(flag: bool, n: u32) {
    assert!(true);
    assert_eq!(flag, true);
    assert!(n == 1);
    assert!(flag, "expected true");
    dbg!(n);
}
pub fn fail() -> ! { panic!("failed") }
pub fn later() -> ! { todo!() }
pub fn absent() -> ! { unimplemented!() }
pub fn impossible() -> ! { unreachable!() }
