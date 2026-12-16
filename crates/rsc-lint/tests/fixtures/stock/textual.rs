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
    let _ = s.to_owned().len();
    let _ = s.to_owned();
}
fn accept(_: &str) {}
fn borrowed(s: &str) {
    let _ = std::str::from_utf8(&s.as_bytes()[1..4]);
    accept(&s.to_owned());
    accept(s);
}
#[clippy::msrv = "1.78"]
fn older(rr: &&str) {
    let _ = rr.to_string();
}
