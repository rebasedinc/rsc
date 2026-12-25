//! Reads changed records of a crate, and uses each accepted one from another crate.

#![no_main]

#[path = "check_record.rs"]
mod check;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| check::input(bytes));
