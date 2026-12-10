//! Checks the public formatter on arbitrary source bytes.

#![no_main]

#[path = "../formatter_check.rs"]
mod formatter_check;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| formatter_check::input(bytes));
