//! Exercises native rules and scoped expectations on arbitrary Rust source.

#![no_main]

#[path = "check_source.rs"]
mod check;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| check::input(bytes));
