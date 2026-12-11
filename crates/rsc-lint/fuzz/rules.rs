//! Exercises validation of captured workspace rule bytes.

#![no_main]

#[path = "check_rules.rs"]
mod check;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| check::input(bytes));
