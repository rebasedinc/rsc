//! String methods: the pattern, the count of a split and the depth of a reference decide the report.
#![warn(clippy::case_sensitive_file_extension_comparisons, clippy::collapsible_str_replace)]
#![warn(clippy::inefficient_to_string, clippy::manual_c_str_literals, clippy::manual_split_once)]
#![warn(clippy::needless_character_iteration, clippy::needless_splitn, clippy::redundant_as_str)]
#![warn(clippy::string_from_utf8_as_bytes, clippy::string_lit_chars_any, clippy::suspicious_splitn)]
#![allow(unused)]
use std::ffi::CStr;
fn text(s: &str, rr: &&str, owned: String, c: char) {
    let _ = s.ends_with(".rs");
    let _ = s.ends_with("rs");
    let _ = s.replace('a', "_").replace('b', "_");
    let _ = s.replace('a', "_").replace('b', "-");
    let _ = rr.to_string();
    let _ = s.to_string();
    let _ = CStr::from_bytes_with_nul(b"hello\0").unwrap();
    let _ = CStr::from_bytes_with_nul(s.as_bytes());
    let _ = s.chars().all(|x| x.is_ascii());
    let _ = s.chars().all(|x| x.is_alphabetic());
    let _ = s.splitn(2, ',').nth(1);
    let _ = s.splitn(3, ',').nth(1);
    let _ = s.splitn(1, ',');
    let _ = s.splitn(2, ',');
    let _ = owned.as_str().as_bytes();
    let _ = owned.as_str();
    let _ = std::str::from_utf8(s.as_bytes());
    let _ = std::str::from_utf8(b"hello");
    let _ = "abcd".chars().any(|x| x == c);
    let _ = s.chars().any(|x| x == c);
}
fn borrowed(s: &str) {
    let _ = std::str::from_utf8(&s.as_bytes()[1..4]);
}
#[clippy::msrv = "1.78"]
fn older(rr: &&str) {
    let _ = rr.to_string();
}
