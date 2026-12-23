//! A call of the standard library decides by the type of its receiver. A local method with the same name stays silent.
#![warn(clippy::big_endian_bytes, clippy::chars_last_cmp, clippy::chars_next_cmp, clippy::create_dir)]
#![warn(clippy::double_ended_iterator_last, clippy::exit, clippy::expect_used, clippy::filetype_is_file)]
#![warn(clippy::filter_map_next, clippy::from_str_radix_10, clippy::host_endian_bytes)]
#![warn(clippy::is_digit_ascii_radix, clippy::iter_cloned_collect, clippy::iter_filter_is_ok)]
#![warn(clippy::iter_filter_is_some, clippy::little_endian_bytes, clippy::manual_contains)]
#![warn(clippy::manual_next_back, clippy::map_clone, clippy::mem_forget, clippy::no_effect_replace)]
#![warn(clippy::option_as_ref_cloned, clippy::repeat_once, clippy::search_is_some, clippy::single_char_add_str)]
#![warn(clippy::single_char_pattern, clippy::size_of_ref, clippy::skip_while_next)]
#![warn(clippy::str_split_at_newline, clippy::str_to_string, clippy::string_extend_chars)]
#![warn(clippy::string_lit_as_bytes, clippy::to_digit_is_some, clippy::trim_split_whitespace)]
#![warn(clippy::io_other_error, clippy::manual_pattern_char_comparison, clippy::unnecessary_join, clippy::unwrap_used)]
#![allow(unused, deprecated)]
use std::fs::{self, FileType};
use std::process;
use std::mem;
use std::time::Duration;

fn standard(bytes: u32, path: &str, kind: FileType, owned: String, value: Option<u8>, result: Result<u8, u8>) {
    let _ = bytes.to_be_bytes();
    let _ = bytes.to_le_bytes();
    let _ = bytes.to_ne_bytes();
    let _ = bytes.count_ones();
    let _ = fs::create_dir(path);
    let _ = fs::create_dir_all(path);
    let _ = kind.is_file();
    let _ = kind.is_dir();
    let _ = u32::from_str_radix(path, 10);
    let _ = u32::from_str_radix(path, 16);
    let _ = value.unwrap();
    let _ = value.expect("empty");
    let _ = result.unwrap_err();
    let _ = result.expect_err("success");
    let _ = result.ok().expect("error");
    let _ = result.err().expect("ok");
    let _ = value.unwrap_or(1);
    let _ = result.is_ok();
    let _ = value.is_none();
    let _ = value.as_ref().cloned();
    let _ = value.as_ref().copied();
    let _ = mem::size_of_val(&path);
    let _ = mem::size_of_val(path);
    mem::forget(owned);
    process::exit(1);
}

fn text(s: &str, mut buf: String, list: &[&str], c: char) {
    let _ = s.to_string();
    let _ = s.to_owned();
    let _ = s.repeat(1);
    let _ = s.repeat(2);
    let _ = s.trim().split_whitespace();
    let _ = s.split_whitespace();
    let _ = s.split('\n');
    let _ = s.split(',');
    let _ = s.replace("a", "a");
    let _ = s.replace('a', "b");
    let _ = s.replace("x", "");
    let _ = s.is_empty();
    let _ = c.is_digit(10);
    let _ = c.is_digit(4);
    let _ = c.to_digit(8).is_some();
    let _ = c.to_digit(8);
    let _ = s.starts_with("a");
    let _ = s.starts_with("abc");
    let _ = s.chars().next() == Some('a');
    let _ = s.chars().last() == Some('z');
    let _ = s.chars().next();
    let _ = s.chars().last();
    let _ = list.join("");
    let _ = list.join(" ");
    buf.push_str("a");
    buf.push_str("ab");
    buf.extend(s.chars());
    buf.push_str(s);
    let _ = s.as_bytes();
    let _ = "string".as_bytes();
}

fn iter(a: &[u32], values: &[Option<u32>], r: &[Result<u32, u8>], mut it: impl Iterator<Item = u32>) {
    let _ = a.iter().cloned().collect::<Vec<_>>();
    let _ = a.iter().copied();
    let _ = values.iter().filter(|x| x.is_some());
    let _ = r.iter().filter(|x| x.is_ok());
    let _ = values.iter().filter_map(|x| *x).next();
    let _ = values.iter().find_map(|x| *x);
    let _ = it.skip_while(|x| *x == 0).next();
    let _ = a.iter().find(|x| **x != 0).is_some();
    let _ = a.iter().find(|x| **x != 0);
    let _ = a.iter().rev().next();
    let _ = a.iter().next_back();
    let _ = a.iter().map(|x| *x);
    let _ = a.iter().map(|x| x + 1);
    let _ = a.iter().last();
    let _ = a.last();
    let _ = a.iter().any(|x| *x == 1);
    let _ = a.contains(&1);
}

fn more(s: &str, list: &[&str], values: Vec<Option<u8>>, results: Vec<Result<u8, u8>>) {
    let _ = s.split(' ').last();
    let _ = s.trim().split('\n');
    let _ = list.iter().map(|x| x.to_uppercase()).collect::<Vec<_>>().join("");
    let _ = values.into_iter().filter(Option::is_some);
    let _ = results.into_iter().filter(Result::is_ok);
}

struct Local;
impl Local {
    fn unwrap(&self) {}
    fn to_be_bytes(&self) {}
    fn repeat(&self, _: usize) {}
}
fn other(local: Local) {
    local.unwrap();
    local.to_be_bytes();
    local.repeat(1);
}
mod errors {
    use std::io::{self, Error, ErrorKind};
    fn a(e: String) {
        let _ = io::Error::new(io::ErrorKind::Other, "bad");
        let _ = Error::new(ErrorKind::Other, e);
        let _ = std::io::Error::new(std::io::ErrorKind::NotFound, "x");
    }
    #[clippy::msrv = "1.73"]
    fn b() { let _ = io::Error::new(io::ErrorKind::Other, "bad"); }
}
mod same_names {
    enum ErrorKind { Other }
    struct Error;
    impl Error { fn new(kind: ErrorKind, text: &str) -> Self { Error } }
    fn a() { let _ = Error::new(ErrorKind::Other, "bad"); }
}
fn patterns(s: &str, x: char) {
    s.split(|c: char| x == 'a' || x == 'b').count();
    s.split(|c| c == 'a' || c == 'b').count();
    s.split(|c: char| c == x || c == 'b').count();
    s.split(|c: char| matches!(c, 'a' | 'b')).count();
    s.split(|c: char| matches!(c, 'a'..='c' | 'e')).count();
    s.trim_matches(|c: char| c != 'a').len();
    s.find(char::is_whitespace);
    s.strip_prefix("a"); s.strip_prefix("\n"); s.strip_prefix("'"); s.strip_prefix(r"\"); s.strip_prefix("é"); s.strip_prefix("ab");
    s.split("x").map(str::to_string).count();
}
fn radix(s: &str, t: String, c: char, n: u32) {
    let _ = i64::from_str_radix(&t, 10);
    let _ = i64::from_str_radix(&(s.to_string() + "1"), 10);
    let _ = i64::from_str_radix(&format!("{s}1"), 10);
    let _ = i64::from_str_radix("1", n);
    let _ = c.to_digit(n).is_none();
    let _ = !c.to_digit(10).is_some();
    let _ = char::to_digit(c, 8).is_some();
}
fn bytes(a: [u8; 4], n: u32) {
    let _ = u32::from_be_bytes(a); let _ = u32::from_le_bytes(a); let _ = u32::from_ne_bytes(a);
    let _ = u32::to_be_bytes(n);
    let _ = "a\u{e9}".as_bytes(); let _ = "long text of more than thirty-two bytes here".as_bytes(); let _ = include_str!("library.rs").as_bytes();
    let _ = "text".to_string().as_bytes(); let _ = "text".bytes();
}
