//! A use of an item that `clippy.toml` forbids, by each path that can name the item.
#![warn(clippy::disallowed_fields, clippy::disallowed_macros, clippy::disallowed_methods, clippy::disallowed_names)]
#![warn(clippy::disallowed_types)]
#![allow(unused)]
use std::collections::HashMap;
pub use std::collections::HashSet as Set;
pub use std::collections::{BTreeMap, HashSet as Seen};
use std::{io::Write, mem::swap, sync::Mutex as Lock, time::Instant};
mod re { pub use std::collections::HashMap as Map; pub use std::*; }
thread_local! { static A00: u8 = 1; }
fn a01() { println!("x"); }
fn a02() { std::println!("x"); }
fn a03() { use std::println as say; say!("x"); }
fn a04() { let a = vec![1]; }
fn a05() { eprintln!("x"); }
mod a06 { macro_rules! eprint { ($a:expr) => { $a } } fn f() { eprint!(1); } }
fn a07() { println!("{}", { println!("y"); 1 }); }
fn a08() { println! { "x" } println!("y"); }
fn a09() { eprint!("x"); }
fn a10() -> usize { std::format!("{}", std::vec![1].len()).len() }
mod a11 { mod println {} fn vec() {} fn f() { println!("x"); let a = vec![1]; } }
mod a12 { macro_rules! own { ($a:expr) => { $a } } use own as dbg; fn f() { dbg!(1); } }
fn b01(a: Option<u8>) -> u8 { a.unwrap() }
fn b02(a: Option<u8>) -> u8 { Option::unwrap(a) }
fn b03(a: Result<u8, ()>) -> u8 { a.unwrap() }
fn b04() -> Instant { Instant::now() }
fn b05() -> Option<Instant> { true.then(std::time::Instant::now) }
fn b06(a: String) { drop(a); }
fn b07(a: std::ops::Range<u8>) -> u8 { a.sum() }
fn b08() { let a = Vec::<u8>::new(); }
fn b09(a: &mut u8, b: &mut u8) { std::mem::swap(a, b); swap(a, b); }
fn b10() -> String { String::from("a") }
fn b11() -> String { "a".into() }
fn b12(a: &str, b: String) -> String { a.to_uppercase() + &b.to_uppercase() }
fn b13(a: &mut [u8]) { a.sort(); let mut b = a.to_vec(); b.sort(); }
fn b14(a: &String) -> String { a.clone() }
fn b15() { let f: fn(u8) = drop; f(1); }
struct S1; impl S1 { fn unwrap(self) -> u8 { 1 } }
fn b16(a: S1) -> u8 { a.unwrap() }
fn b17(a: Option<u8>) { assert!(a.unwrap() == 1, "{}", a.unwrap()); }
fn b18(a: Option<u8>) -> u8 { *a.as_ref().unwrap() }
fn b19(a: Option<Option<u8>>) -> Option<u8> { a.map(Option::unwrap) }
fn b20() { let _ = std::env::var("X"); }
fn b21(a: &str, b: String) -> usize { a.len() + b.len() }
fn b22(a: std::path::PathBuf) -> bool { a.exists() }
fn b23() -> String { let a: u8 = Default::default(); String::default() }
fn b24() { let _ = u32::from_str_radix("1", 2); }
fn b25(swap: u8) -> u8 { swap }
const B26: fn(u8) = drop;
fn b27() { fn drop(a: u8) {} drop(1); }
fn b28(a: &[Option<u8>]) -> u8 { a[0].unwrap().max(1) }
fn b29(mut a: Vec<String>) -> usize { a.sort(); a.iter().map(|b| b.len()).sum::<usize>() }
fn b30(a: &str) -> String { a.to_owned().to_uppercase() }
fn b31(a: Option<&str>) -> Vec<u8> { let b = a.unwrap(); std::mem::drop(b); Vec::from(b.as_bytes()) }
mod b32 { mod made { macro_rules! make { () => { pub fn drop(a: u8) {} } } make!(); } use made::drop; fn f() { drop(1); } }
fn c01(a: HashMap<u8, u8>) {}
fn c02() -> usize { HashMap::<u8, u8>::new().len() }
fn c03(a: std::collections::hash_map::HashMap<u8, u8>) {}
fn c04(a: Seen<u8>, b: re::Map<u8, u8>, c: re::sync::Mutex<u8>) {}
fn c05(a: Lock<u8>) {}
fn c06(a: &mut dyn Write) {}
fn c07<T: Write>(a: T) {}
fn c08(a: impl std::io::Write) {}
struct S2; impl Write for S2 { fn write(&mut self, a: &[u8]) -> std::io::Result<usize> { Ok(1) } fn flush(&mut self) -> std::io::Result<()> { Ok(()) } }
fn c09() -> u128 { u128::MAX }
fn c10(a: u8) -> u128 { a as u128 }
mod c11 { use std::collections::*; fn f() { let a: HashSet<u8> = HashSet::new(); } }
fn c12<T>(a: T) where T: Iterator<Item = u8> {}
fn c13<Into>(a: Into) {}
fn c14() { let a = <HashMap<u8, u8>>::new(); }
fn c15() { let a: BTreeMap<u8, HashMap<u8, u8>> = BTreeMap::new(); }
type C16 = HashMap<u8, u8>;
fn c17(a: C16) {}
trait C18: Write { type A: Write; }
static C19: std::sync::Mutex<u8> = std::sync::Mutex::new(1);
fn c20(a: std::net::Ipv4Addr) -> std::net::IpAddr { std::net::IpAddr::V4(a) }
fn c21() { use std::collections::HashMap; let a: HashMap<u8, u8> = HashMap::new(); }
trait C22 {} impl C22 for HashMap<u8, u8> {} impl C22 for Vec<HashMap<u8, u8>> {}
struct C23<T = HashMap<u8, u8>> { a: Vec<T>, b: [u128; 2] }
enum C24 { A(HashMap<u8, u8>), B { a: Lock<u8> } }
fn c25(a: &dyn Iterator<Item = HashMap<u8, u8>>) -> usize { size_of::<HashMap<u8, u8>>() }
impl C23<u8> { const A: Option<HashMap<u8, u8>> = None; fn f(&self) -> Self { Self { a: Vec::new(), b: self.b } } }
fn c26() -> String { Into::into("a") }
fn d01(a: std::ops::Range<u8>) -> u8 { a.start }
fn d02(a: std::ops::RangeInclusive<u8>) -> u8 { *a.start() }
fn d03(std::ops::Range { start, end }: std::ops::Range<u8>) -> u8 { start }
fn d04(a: std::ops::RangeFrom<u8>) -> u8 { a.start }
fn d05(a: &std::ops::Range<u8>) -> u8 { let std::ops::Range { start: b, .. } = a; a.start }
struct S3 { start: u8 }
fn d06(a: S3) -> u8 { a.start }
fn d07() -> std::ops::Range<u8> { std::ops::Range { start: 1, end: 2 } }
fn e01() { let foo = 1; let tmp = 2; let mut baz = 3; }
fn e02(tmp: u8, quux: u8) {}
fn e03() { let _ = |foo: u8| foo; }
fn e04(a: (u8, u8)) { let (foo, x) = a; if let Some(tmp) = Some(1) {} }
struct S4 { foo: u8 }
fn e05(S4 { foo }: S4) {}
fn e06(S4 { foo: a }: S4) {}
trait E07 { fn f(foo: u8); }
unsafe extern "C" { fn e08(foo: u8); }
type E09 = fn(foo: u8);
fn e10() { let r#foo = 1; }
#[allow(clippy::disallowed_types)] fn f01(a: HashMap<u8, u8>) {}
#[expect(clippy::disallowed_methods)] fn f02(a: Option<u8>) -> u8 { a.unwrap() }
