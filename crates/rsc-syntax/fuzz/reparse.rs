//! Compares incremental and complete syntax trees for arbitrary replacements and undo.

#![no_main]

#[path = "check_reparse.rs"]
mod check;

libfuzzer_sys::fuzz_target!(|bytes: &[u8]| check::input(bytes));
