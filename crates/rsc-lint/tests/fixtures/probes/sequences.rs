//! The rules on iterators and on owned copies, and the names of standard methods: the receiver decides the report.
#![warn(clippy::iter_kv_map, clippy::manual_filter_map, clippy::manual_find_map, clippy::should_implement_trait)]
#![warn(clippy::unnecessary_fold, clippy::unnecessary_to_owned)]
#![allow(unused, clippy::redundant_clone)]
use std::{borrow::Cow, collections::{BTreeMap, HashMap, HashSet, VecDeque}, ffi::{OsStr, OsString}, ops::Deref};
use std::path::{Path, PathBuf};
#[derive(Clone, Copy, PartialEq)] pub enum Kind { One(u8), Two }
pub struct Bag(Vec<u8>);
impl Bag {
    fn iter(&self) -> std::slice::Iter<'_, u8> { self.0.iter() }
    fn contains(&self, x: &String) -> bool { x.is_empty() }
    fn fold(self, x: u8, f: impl Fn(u8, u8) -> u8) -> u8 { f(x, 1) }
}
pub struct Name(String);
impl AsRef<str> for Name { fn as_ref(&self) -> &str { &self.0 } }
impl std::fmt::Display for Name { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("a") } }
fn see<T>(_: T) {}
fn text(_: &str) {}
fn slice(_: &[u8]) {}
fn path(_: &Path) {}
fn owner(_: &String) {}
fn both(_: &str, _: String) {}
fn by_ref(_: impl AsRef<str>) {}
fn by_path<P: AsRef<Path>>(_: P) {}
fn by_deref<D: Deref<Target = str>>(_: D) {}
fn by_two<P: AsRef<Path> + Clone>(_: P) {}
fn held<P: AsRef<str>>(p: P) -> Option<P> { Some(p) }
async fn later<P: AsRef<str>>(_: P) {}

// iter_kv_map
fn a01(m: &HashMap<u8, u8>) -> usize { m.iter().map(|(k, _)| *k).filter(|k| *k > 1).count() }
fn a02(m: &BTreeMap<u8, u8>) -> usize { m.iter().map(|(_, v)| v).count() }
fn a03(m: HashMap<u8, u8>) -> usize { m.into_iter().map(|(k, _)| k).count() }
fn a04(m: HashMap<u8, u8>) -> usize { m.into_iter().map(|(_, v)| v + 2).count() }
fn a05(m: &mut HashMap<u8, u8>) -> usize { m.iter_mut().map(|(_, v)| *v).count() }
fn a06(m: &HashMap<u8, u8>) -> usize { m.into_iter().map(|(k, _)| k).count() }
fn a07(m: &HashMap<u8, u8>) -> usize { m.into_iter().map(|(_, v)| v).count() }
fn a08(m: &HashMap<u8, u8>) -> usize { m.iter().map(|(k, v)| k + v).count() }
fn a09(m: &HashMap<u8, Option<u8>>) -> usize { m.iter().filter_map(|(_, v)| *v).count() }
fn a10(m: &HashMap<u8, Vec<u8>>) -> usize { m.iter().flat_map(|(_, v)| v).count() }
fn a11(m: &[(u8, u8)]) -> usize { m.iter().map(|(k, _)| k).count() }
fn a12(m: &HashMap<u8, u8>, n: u8) -> usize { m.iter().map(move |(_, v)| v + n).count() }
fn a13(m: &mut HashMap<u8, u8>) -> usize { m.into_iter().map(|(_, v)| v).count() }
fn a14(m: &HashMap<(u8, u8), u8>) -> usize { m.iter().map(|((a, _), _)| a).count() }
fn a15(m: &mut &HashMap<u8, u8>) -> usize { m.into_iter().map(|(_, v)| v).count() }
fn a16(m: &mut HashMap<u8, u8>) -> usize { m.into_iter().map(|(k, _)| k).count() }

// unnecessary_fold
fn b01(v: &[u8]) -> bool { v.iter().fold(false, |a, x| a || *x > 1) }
fn b02(v: &[u8]) -> bool { v.iter().fold(true, |a, x| a && *x > 1) }
fn b03(v: &[u8]) -> u8 { v.iter().fold(0, |a, x| a + x) }
fn b04(v: &[u8]) -> u8 { v.iter().fold(1, |a, x| a * x) }
fn b05(v: Vec<u8>) -> u8 { v.into_iter().fold(0, |a, x| a + x) }
fn b06(v: Vec<u8>) { let x: u8 = v.into_iter().fold(0, |a, x| a + x); see(x); }
fn b07(v: &[u8]) -> bool { v.iter().fold(false, |a, x| a || a && *x > 1) }
fn b08(v: &[u8]) -> u8 { v.iter().fold(1, |a, x| a + x) }
fn b09(v: &[u8]) -> bool { v.iter().fold(true, |a, x| a || *x > 1) }
fn b10(v: &[u8]) -> bool { v.iter().fold(false, |a, &x| a || x > 1) }
fn b11(v: &[u8]) -> bool { !v.iter().fold(false, |a, x| a || *x > 1) }
fn b12(v: Vec<u8>) -> u8 { v.into_iter().fold(0, u8::wrapping_add) }
fn b13(v: Vec<u8>) -> u8 { v.into_iter().fold(0, |a, x| x + a) }
fn b14(v: Bag) -> u8 { v.fold(0, |a, x| a + x) }
fn b15(v: Vec<f64>) -> f64 { v.into_iter().fold(0.0, |a, x| a + x) }
fn b16(v: &[Vec<u8>]) -> usize { v.iter().map(|x| x.len()).fold(0, |a, x| a + x) }

// manual_find_map, manual_filter_map
fn c01(v: Vec<Option<u8>>) -> Option<u8> { v.into_iter().find(|x| x.is_some()).map(|x| x.unwrap()) }
fn c02(v: Vec<Result<u8, u8>>) -> Option<u8> { v.into_iter().find(|x| x.is_ok()).map(|x| x.unwrap()) }
fn c03(v: &[&str]) -> Vec<u8> { v.iter().filter(|x| x.parse::<u8>().is_ok()).map(|x| x.parse::<u8>().unwrap()).collect() }
fn c04(v: &[&str]) -> Option<u8> { v.iter().find(|x| x.parse::<u8>().is_ok()).map(|x| x.parse::<u8>().unwrap()) }
fn c05(v: &[&str]) -> Option<u16> { v.iter().find(|x| x.parse::<u8>().is_ok()).map(|x| x.parse::<u16>().unwrap()) }
fn c06(v: &[Kind]) -> Vec<u8> { v.iter().filter(|x| matches!(x, Kind::One(_))).map(|x| match x { Kind::One(n) => *n, _ => unreachable!() }).collect() }
fn c07(v: &[Kind]) -> Vec<u8> { v.iter().filter(|x| matches!(x, Kind::One(n) if *n > 1)).map(|x| match x { Kind::One(n) => *n, _ => unreachable!() }).collect() }
fn c08(v: Vec<Option<u8>>) -> Vec<u8> { v.into_iter().filter(|x| x.is_some()).map(|x| x.unwrap_or(1)).collect() }
fn c09(v: &[Option<u8>]) -> Vec<u8> { v.iter().copied().filter(|x| x.is_some()).map(|y| y.expect("a")).collect() }

// unnecessary_to_owned: a place that takes a reference
fn d01(s: &str) { text(&s.to_string()); }
fn d02(s: &str) { text(&s.to_owned()); }
fn d03(s: &str) { owner(&s.to_string()); }
fn d04(s: String) { text(&s.to_string()); }
fn d05(s: &String) { text(&s.to_string()); }
fn d06(s: &[u8]) { slice(&s.to_vec()); }
fn d07(s: Vec<u8>) { slice(&s.to_vec()); }
fn d08(s: &Path) { path(&s.to_path_buf()); }
fn d09(s: Cow<'_, str>) { text(&s.into_owned()); }
fn d10(s: &Name) { text(&s.to_string()); }
fn d11(s: u8) { text(&s.to_string()); }
fn d12(s: [u8; 3]) { slice(&s.to_vec()); }
fn d13(s: &str) { both(&s.to_owned(), s.to_owned()); }
fn d14(s: &OsStr) { let x: &OsStr = &s.to_os_string(); see(x); }
fn d15(s: &str) -> usize { let x = &s.to_owned(); x.len() }
fn d16(s: &str, v: &mut Vec<String>) { v.push(s.to_owned()); }
fn d17(s: Box<str>) { text(&s.to_string()); }

// unnecessary_to_owned: a function with a bound
fn e01(s: &str) { by_ref(s.to_string()); }
fn e02(s: String) { by_ref(s.to_string()); }
fn e03(s: &Path) { by_path(s.to_path_buf()); }
fn e04(s: &Path) { by_path(&s.to_path_buf()); }
fn e05(s: &str) { by_deref(s.to_string()); }
fn e06(s: String) { by_deref(s.to_string()); }
fn e07(s: &Path) { by_two(s.to_path_buf()); }
fn e08(s: &str) -> Option<String> { held(s.to_string()) }
async fn e09(s: &str) { later(s.to_string()).await; }
fn e10(s: &Name) { by_ref(s.to_string()); }
fn e11(s: u8) { by_ref(s.to_string()); }

// unnecessary_to_owned: iterators, keys and text
fn f01(s: &[u8]) -> usize { s.to_vec().into_iter().count() }
fn f02(s: &[String]) -> Vec<String> { s.to_vec().into_iter().collect() }
fn f03(s: &str) -> usize { s.to_string().split(',').count() }
fn f04(s: &[String]) { for x in s.to_vec() { text(&x); } }
fn f05(s: &[String]) { for x in s.to_vec() { see(x); } }
fn f06(s: Vec<String>) { for x in s.to_owned() { text(&x); } }
fn f07(s: &[String]) { for x in s.iter().cloned() { text(&x); } }
fn f08(s: &HashSet<String>, x: &str) -> bool { s.contains(&x.to_string()) }
fn f09(s: &HashMap<String, u8>, x: &str) -> Option<u8> { s.get(&x.to_owned()).copied() }
fn f10(s: &[String], x: &str) -> bool { s.contains(&x.to_string()) }
fn f11(s: &Bag, x: &str) -> bool { s.contains(&x.to_string()) }
fn f12(s: &HashSet<Vec<u8>>, x: &[u8]) -> bool { s.contains(&x.to_vec()) }
fn f13(s: &[u8]) { text(&String::from_utf8(s.to_vec()).unwrap()); }
fn f14(s: Vec<u8>) { text(&String::from_utf8(s.to_vec()).unwrap()); }
fn f15(s: &HashSet<&str>, x: &str) -> bool { s.contains(x) }
fn f16(s: &VecDeque<String>, i: &str) -> bool { s.contains(&i.to_string()) }
fn f17(s: &mut HashMap<String, u8>, x: &str) { s.remove(&x.to_string()); }
fn f18(s: &[PathBuf]) { for x in s.iter().cloned() { if x.is_file() { see(1); } } }
fn f19(mut s: Vec<u8>) { for x in s.to_vec() { s.push(x); } }

// should_implement_trait
pub struct T1(u8);
#[derive(Clone, Copy)] pub struct T2(u8);
pub struct T3<T>(T);
impl T1 {
    pub fn add(self, o: T1) -> T1 { o }
    pub fn sub(&self, o: T1) -> T1 { o }
    pub fn default() -> Self { T1(1) }
    pub fn eq(&self, o: &T1) -> bool { self.0 == o.0 }
    pub fn from_str(s: &str) -> Self { T1(1) }
    pub fn next(&mut self) -> Option<u8> { None }
    pub fn deref(&self) -> &u8 { &self.0 }
    pub fn hash(&self) -> u8 { 1 }
    fn not(self) -> T1 { self }
    pub(crate) fn neg(self) -> T1 { self }
    pub const fn shl(self, o: u8) -> T1 { self }
    pub fn mul<U>(self, o: U) -> T1 { self }
}
impl T2 {
    pub fn add(&self, o: T2) -> T2 { o }
    pub fn as_ref(&self) -> &u8 { &self.0 }
    pub fn from_iter(i: Vec<u8>) -> Self { T2(1) }
    pub fn into_iter(self) -> std::vec::IntoIter<u8> { vec![1].into_iter() }
}
impl<T> T3<T> {
    pub fn borrow(&self) -> &T { &self.0 }
    pub fn div(self, o: T3<T>) -> T3<T> { o }
    pub fn from_iter<U>(i: U) -> Option<Self> { None }
}
struct Hidden(u8);
impl Hidden { pub fn add(self, o: Hidden) -> Hidden { o } }
trait Local { fn add(self, o: u8) -> u8; }
impl Local for T1 { fn add(self, o: u8) -> u8 { o } }
