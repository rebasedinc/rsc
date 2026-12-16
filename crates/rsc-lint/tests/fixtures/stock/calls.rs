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
    let _ = value.map_or(None, |x| Some(x));
    let _ = result.map_or(None, Some);
    let _ = value.map_or(0, |x| x);
    let _ = value.or(Some(1)).unwrap();
    let _ = value.map(|x| x);
    let _ = value.map(|x| x + 1);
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
    let _ = values.iter().copied().filter_map(|x| x);
    let _ = values.iter().copied().flat_map(|x| x);
    let _ = values.iter().copied().flatten();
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
