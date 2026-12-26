//! Collection rules: the collection, the element type and the later use decide the report.
#![warn(clippy::comparison_to_empty, clippy::manual_pop_if, clippy::manual_retain, clippy::manual_slice_fill)]
#![warn(clippy::needless_range_loop, clippy::single_range_in_vec_init, clippy::unnecessary_map_or)] #![warn(clippy::byte_char_slices, clippy::for_kv_map)]
#![warn(clippy::unused_enumerate_index, clippy::unused_format_specs, clippy::unwrap_or_default, clippy::useless_vec)]
#![allow(unused)]
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, VecDeque};
const S: &str = "";
#[derive(Clone, Copy, PartialEq)] struct Never(u8);
struct Own(Vec<u8>);
impl Own { fn last(&self) -> Option<&u8> { None } fn pop(&mut self) -> Option<u8> { None } fn enumerate(self) -> Vec<(usize, u8)> { Vec::new() } }
fn a01(s: &str) -> bool { s == S }
fn a02() -> bool { S == "" }
fn a03(s: &str) -> bool { s == "" }
fn b01(mut v: Vec<u8>) { if v.last().is_some_and(|x| *x > 2) { v.pop().unwrap(); } }
fn b02(mut v: Own) { if v.last().is_some_and(|x| *x > 2) { v.pop().unwrap(); } }
fn b03(mut v: Vec<u8>) { if v.last().is_some_and(|x| *x > 2) { v.pop().unwrap(); } else { v.push(1); } }
fn c01(mut v: Vec<u8>) { v = v.into_iter().filter(|x| x % 2 == 0).collect(); }
fn c02(mut v: BinaryHeap<u8>) { v = v.into_iter().filter(|x| x % 2 == 0).collect(); }
fn c03(mut v: BTreeMap<u8, u8>) { v = v.into_iter().filter(|t| t.0 % 2 == 0).collect(); }
fn c04(mut v: BTreeSet<u8>) { v = v.into_iter().filter(|x| x % 2 == 0).collect::<BTreeSet<u8>>(); }
fn c05(mut v: HashMap<u8, u8>) { v = v.into_iter().filter(|t| t.0 % 2 == 0).collect(); }
fn c06(mut v: VecDeque<u8>, w: VecDeque<u8>) { v = w.into_iter().filter(|x| x % 2 == 0).collect(); }
fn c07(mut v: Vec<u8>) { v = v.iter().filter(|&x| x % 2 == 0).cloned().collect(); }
fn d01(v: &mut [u8]) { for i in 0..v.len() { v[i] = 1; } }
fn d02(v: &mut [Never]) { for i in 0..v.len() { v[i] = Never(1); } }
fn d03(v: &mut [()]) { for i in 0..v.len() { v[i] = (); } }
fn d04(v: &mut [u8], w: &[u8]) { for i in 0..v.len() { v[i] = w[0]; } }
fn d05() { let mut v = [1, 2]; for i in 0..v.len() { v[i] = 1; } }
fn d06(mut v: [u8; 2]) { for x in &mut v { *x = 1; } }
fn d07(mut v: [u8; 2], w: u8) { for x in &mut v { *x = w; } for x in &mut v { *x += w; } }
fn e01(a: &[u8]) -> u8 { let mut t = 0; for i in 0..a.len() { t += a[i]; } t }
fn e02(a: &[u8], b: &mut [u8]) { let mut c = 0; for i in 3..a.len() { b[c] = a[i]; c += 1; } }
fn e03(a: &[u8]) -> usize { let mut t = 0; for i in 0..a.len() { t += a[i] as usize + i; } t }
fn e04(a: &[u8], b: &[u8]) -> u8 { let mut t = 0; for i in 0..4 { t += a[i] + b[i + 1]; } t }
fn f01() { let a = [0..200]; let b = vec![0..200u8]; let c = [0..2, 3..4]; }
struct Range2 { start: u8, end: u8 }
fn f02() { let a = [Range2 { start: 0, end: 2 }]; let b = ["a".."b"]; let c = [0..=200]; }
fn g01(o: Option<u8>) -> bool { o.map_or(false, |n| n == 1) }
fn g02(o: Option<u8>) -> bool { o.map_or(false, |n| n > 1) }
fn g03(o: Option<u8>) -> bool { o.map_or(true, |n| n != 1) }
fn g04(o: Option<u8>) -> bool { o.map_or(false, |n| n == if n > 1 { n } else { 0 }) }
fn g05(o: Option<f32>, p: Result<u8, f32>) -> bool { o.map_or(false, |n| n == 1.0) && p.map_or(false, |n| n == 1) }
fn h01(v: Vec<u8>) { for (_, x) in v.iter().enumerate() {} for (_i, x) in v.iter().enumerate() {} }
fn h02(v: Own) { for (_, x) in v.enumerate() {} }
fn i01() { println!("{:?}", format_args!("")); println!("{:5}", format_args!("")); println!("{:5.}", 1); }
fn j01(o: Option<Vec<u8>>, r: Result<u8, u8>, p: Option<u8>) { o.unwrap_or(Vec::new()); r.unwrap_or(Default::default()); p.unwrap_or(1); }
fn j02(o: Option<Vec<u8>>, m: &mut BTreeMap<u8, Vec<u8>>) { o.unwrap_or_else(Vec::new); m.entry(1).or_insert_with(Vec::new); }
fn takes(_: &[u8]) {}
fn vectors(_: &Vec<u8>) {}
fn k01() { takes(&vec![1]); vectors(&vec![1]); for x in vec![1, 2] {} let v = vec![1, 2]; v.len(); }
fn k02() -> Vec<u8> { let v = vec![1, 2]; v }
struct Maps(HashMap<u8, u8>, std::sync::Arc<BTreeMap<u8, u8>>);
fn l01(m: &HashMap<u8, u8>) { for (k, _) in m {} for (_, v) in m {} for (_, _) in m {} for (k, v) in m {} }
fn l02(m: HashMap<u8, u8>) { for (k, _) in &m {} for (_, v) in m.iter() {} for (k, _) in m {} }
fn l03(mut m: BTreeMap<u8, u8>) { for (_, v) in &mut m { *v = 1; } for (_, v) in m.iter_mut() { *v = 1; } for (k, _) in m.iter_mut() {} }
fn l04(m: &mut BTreeMap<u8, u8>) { for (_, v) in m { *v = 1; } }
fn l05(m: &HashMap<u8, u8>) { for (_k, v) in m {} for (_k, v) in m { takes(&[*_k]); } for (k, _v) in m {} }
fn l06(m: &&HashMap<u8, u8>) { for (_, v) in m.iter() {} for (_, v) in *m {} for (_, v) in &**m {} }
fn l07(m: &Maps, all: &[Maps]) { for (_, v) in &m.0 {} for (_, v) in m.1.iter() {} for (_, v) in &*m.1 {} for (k, _) in all[0].0.iter() {} }
fn l08(v: &[(u8, u8)], m: &HashMap<u8, u8>) { for (_, x) in v {} for (_, x) in v.iter() {} for (_, x) in m.iter().skip(1) {} }
fn m01(x: u8) { let a = &[b'a', b'b']; let b = [b'a', b'b']; let c: &[u8] = &[b'"', b'\'', b'\\', b'\n', b'\x7f']; let d = &([b'a']); }
fn m02(x: u8) -> bool { let a = &mut [b'a', b'b']; let b = [b'a', 1]; let c = [b'a'; 2]; [b'a', b'b'].contains(&x) || ([b'"']).iter().any(|y| *y == x) }
fn m03() { let a = [b'a', /* b */ b'b']; let b = [b'a', #[cfg(any())] b'b']; let c: [u8; 0] = []; takes(&[b'a']); let d = [b'a', b'b'][0]; }
const M4: [u8; 2] = [b'a', b'b'];
const M5: &[u8] = &[b'a', b'b'];
static M6: [[u8; 2]; 2] = [[b'a', b'b'], [b'c', b'd']];
fn m07(x: [u8; 2]) -> [u8; 2] { for y in [b'a', b'b'] {} if x == [b'a', b'b'] { return [b'a', b'b']; } [b'c', b'd'] }
macro_rules! bytes { ($($b:literal),*) => { [$($b),*] } }
fn m08() { let a = bytes!(b'a', b'b'); let b: Vec<u8> = vec![b'a', b'b']; let c = Some([b'a', b'b']); }
