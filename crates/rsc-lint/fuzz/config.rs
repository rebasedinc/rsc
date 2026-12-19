//! Exercises the `clippy.toml` reader on captured bytes.

#![no_main]

#[path = "check_config.rs"]
mod check;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| check::input(bytes));
