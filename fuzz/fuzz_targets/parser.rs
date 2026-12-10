//! Exercises the lossless tree and its recovery on arbitrary source bytes.

#![no_main]

#[path = "../parser_check.rs"]
mod parser_check;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| parser_check::input(bytes));
