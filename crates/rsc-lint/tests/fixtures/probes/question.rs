//! A `?` whose value only passes through, with coercions and conversions of the error.
#![warn(clippy::needless_question_mark)]
#![allow(unused)]
use std::io;
use std::io::Read;
use std::collections::HashMap;
trait Draw {}
struct S { a: Option<String>, r: Result<u8, io::Error>, m: HashMap<String, String>, v: Vec<String>, b: Option<Box<dyn Draw>> }
#[derive(Debug)] struct E1;
#[derive(Debug)] struct E2;
impl From<E1> for E2 { fn from(_: E1) -> E2 { E2 } }
fn one() -> Result<u8, E1> { Err(E1) }
fn two() -> io::Result<String> { Ok(String::new()) }
impl S {
    fn a01(&self) -> Option<&String> { Some(self.a.as_ref()?) }
    fn a02(&self) -> Option<&str> { Some(self.a.as_ref()?) }
    fn a03(&self) -> Option<&str> { Some(self.a.as_deref()?) }
    fn a04(&self) -> Option<&str> { Some(self.v.get(0)?) }
    fn a05(&self) -> Option<&String> { Some(self.v.get(0)?) }
    fn a06(&self) -> Option<&String> { Some(self.m.get("a")?) }
    fn a07(&self) -> Option<&str> { Some(self.m.get("a")?) }
    fn a08(self) -> io::Result<u8> { Ok(self.r?) }
    fn a09(self) -> Result<u8, io::Error> { Ok(self.r?) }
    fn a10(self) -> Result<u8, Box<dyn std::error::Error>> { Ok(self.r?) }
    fn a11(&self) -> Option<&dyn Draw> { Some(self.b.as_deref()?) }
    fn a12(self) -> Option<Box<dyn Draw>> { Some(self.b?) }
}
fn b01() -> Result<u8, E1> { Ok(one()?) }
fn b02() -> Result<u8, E2> { Ok(one()?) }
fn b03() -> io::Result<String> { Ok(two()?) }
fn b04() -> Result<String, io::Error> { return Ok(two()?); }
fn b05(x: Result<u8, E1>) -> Result<u8, E1> { if true { return Ok(x?) } Ok(one()?) }
fn b06(x: Option<u8>) -> Option<u8> { { Some(x?) } }
fn b07(x: Option<u8>) -> Option<u8> { if true { Some(x?) } else { None } }
fn b08(x: Option<u8>) -> Option<u8> { unsafe { Some(x?) } }
fn b09(x: Option<u8>) -> Option<u8> { let y = || Some(x?); y() }
fn b10(x: Option<u8>) -> Option<u8> { let y = || -> Option<u8> { Some(x?) }; y() }
fn b11(x: Option<u8>) -> std::option::Option<u8> { std::option::Option::Some(x?) }
fn b12(x: Option<u8>) -> Option<u8> { Option::Some(x?) }
fn b13(x: Option<Box<u8>>) -> Option<Box<u8>> { Some(x?) }
struct D1; impl Draw for D1 {}
fn b14(x: Option<Box<D1>>) -> Option<Box<dyn Draw>> { Some(x?) }
fn b15<T>(x: Option<T>) -> Option<T> { Some(x?) }
fn b16<T, U: From<T>>(x: Result<u8, T>) -> Result<u8, U> { Ok(x?) }
fn b17<T>(x: Result<u8, T>) -> Result<u8, T> { Ok(x?) }
fn b18(x: Option<&'static [u8; 3]>) -> Option<&'static [u8]> { Some(x?) }
fn b19(x: Option<&'static [u8]>) -> Option<&'static [u8]> { Some(x?) }
fn b20(s: &str) -> Option<usize> { Some(s.find('x')?) }
fn b21(s: &str) -> Result<usize, std::num::ParseIntError> { Ok(s.parse()?) }
fn b22(s: &str) -> Result<usize, std::num::ParseIntError> { Ok(s.parse::<usize>()?) }
fn b23(s: &str) -> Result<usize, String> { Ok(s.parse::<usize>().map_err(|e| e.to_string())?) }
fn b24(s: &str) -> Option<char> { Some(s.chars().next()?) }
fn b25(x: Option<fn(u8) -> u8>) -> Option<fn(u8) -> u8> { Some(x?) }
fn b26(x: Option<&mut u8>) -> Option<&u8> { Some(x?) }
async fn b27(x: Option<u8>) -> Option<u8> { Some(x?) }
fn b28(x: Option<(u8, u8)>) -> Option<(u8, u8)> { return Some(x?) }
fn b29(x: Option<u8>) -> Option<u8> { let z = Some(x?); z }
fn b30(x: Option<u8>) -> Option<Option<u8>> { Some(Some(x?)) }
fn b31(f: &mut std::fs::File, b: &mut [u8]) -> io::Result<usize> { Ok(f.read(b)?) }
fn b35(f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { Ok(write!(f, "a")?) }
fn b32(x: Option<u8>) -> Option<u8> { match x { Some(1) => None, _ => Some(x?) } }
fn b33(x: Option<u8>) -> Option<u8> { (Some(x?)) }
fn b34(x: Option<u8>) -> Option<u8> { Some((x?)) }
