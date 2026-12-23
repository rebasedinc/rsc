//! Elements of a sequence: the type of the receiver, a constant index and the later use decide the report.
#![warn(clippy::chunks_exact_to_as_chunks, clippy::clear_with_drain, clippy::drain_collect)]
#![warn(clippy::extend_with_drain, clippy::get_first, clippy::get_last_with_len, clippy::get_unwrap)]
#![warn(clippy::into_iter_on_ref, clippy::iter_count, clippy::iter_next_slice, clippy::iter_nth)]
#![warn(clippy::iter_nth_zero, clippy::iter_out_of_bounds, clippy::iter_skip_next, clippy::iter_skip_zero)]
#![warn(clippy::iterator_step_by_zero, clippy::manual_clear, clippy::manual_contains)]
#![warn(clippy::stable_sort_primitive, clippy::unnecessary_sort_by, clippy::vec_resize_to_zero)]
#![allow(unused)]
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, LinkedList, VecDeque};
const SIZE: usize = 4;
struct Own(Vec<u8>);
impl Own {
    fn get(&self, i: usize) -> Option<&u8> { self.0.get(i) }
    fn iter(&self) -> std::vec::IntoIter<u8> { self.0.clone().into_iter() }
    fn sort(&mut self) {}
    fn truncate(&mut self, n: usize) {}
}
struct Held { tokens: Vec<u8>, map: HashMap<usize, u8>, deque: VecDeque<u8> }
fn a01(a: &[u8], d: &VecDeque<u8>, o: &Own, h: &Held) { a.get(0); d.get(0); o.get(0); h.map.get(&0); a.get(1); h.tokens.get(0); h.deque.get(0usize); }
fn a02(v: Vec<u8>, b: Box<[u8]>, c: [u8; 3], s: &str) { v.get(0); b.get(0); c.get(0); s.get(0..1); v.get(0).copied(); (&v).get(0); v.get(0..1); }
fn a03(v: Vec<u8>, d: VecDeque<u8>, h: Held) { v.get(v.len() - 1); d.get(d.len() - 1); v.get(d.len() - 1); v.get(v.len() - 2); h.tokens.get(h.tokens.len() - 1); }
fn a04(mut v: Vec<u8>, i: usize) { v.get(i).unwrap(); *v.get(i).unwrap(); *v.get_mut(i).unwrap() = 1; v.get(0).unwrap(); v.get(i).unwrap().count_ones(); let x = v.get(i).unwrap(); v.get(1..).unwrap(); }
fn a05(m: HashMap<u8, u8>, mut b: BTreeMap<u8, Vec<u8>>, d: VecDeque<u8>) { m.get(&1).unwrap(); b.get(&1).unwrap(); b.get_mut(&1).unwrap(); d.get(1).unwrap(); let x = *m.get(&1).unwrap(); m.get(&1); }
fn b01(a: &[u8]) { a.chunks_exact(SIZE); a.chunks_exact(2); a.chunks_exact(a.len()); for c in a.chunks_exact(3) {} }
#[clippy::msrv = "1.87"] fn b02(a: &[u8]) { a.chunks_exact(2); }
fn b03(a: &mut [u8], v: Vec<u16>) { a.chunks_exact_mut(2); v.chunks_exact(SIZE * 2); v.chunks_exact(0x10).remainder(); }
fn c01(mut v: Vec<u8>, mut w: Vec<u8>, mut d: VecDeque<u8>, mut s: String) { v.drain(..); w.drain(0..); d.drain(..); s.drain(..); }
fn c02(mut v: Vec<u8>, n: usize) { v.drain(..n); v.drain(1..); v.drain(..v.len()); v.drain(0..v.len()); v.drain(..).count(); v.drain(..).for_each(drop); }
fn c03(mut v: Vec<u8>, mut h: HashMap<u8, u8>, mut s: HashSet<u8>, mut b: BinaryHeap<u8>) { h.drain(); s.drain(); b.drain(); v.drain(0..=3); }
fn c04(mut v: Vec<u8>, w: &mut Vec<u8>, mut d: VecDeque<u8>) -> Vec<u8> { let a: Vec<_> = v.drain(..).collect(); let b = d.drain(..).collect::<VecDeque<_>>(); let c: BTreeSet<u8> = v.drain(..).collect(); w.drain(..).collect() }
fn c05(mut h: HashMap<u8, u8>, mut s: HashSet<u8>, mut b: BinaryHeap<u8>, mut t: String) { let a: HashMap<_, _> = h.drain().collect(); let c: HashSet<_> = s.drain().collect(); let d: BinaryHeap<_> = b.drain().collect(); let e: String = t.drain(..).collect(); }
fn c06(mut v: Vec<u8>, w: &mut Vec<u8>, mut d: VecDeque<u8>) { v.extend(w.drain(..)); w.extend(v.drain(1..)); d.extend(v.drain(..)); v.extend(d.drain(..)); let mut z = vec![1]; v.extend(z.drain(..)); v.extend(z.drain(0..)); }
fn d01(mut v: Vec<u8>, mut s: String, mut d: VecDeque<u8>, mut o: Own) { v.truncate(0); s.truncate(0); d.truncate(0); o.truncate(0); v.truncate(1); v.resize(0, 1); v.resize(0, 0); d.resize(0, 1); v.resize(1, 0); }
fn d02(mut v: Vec<u8>, mut w: Vec<String>, mut x: Vec<&str>, mut y: Vec<(u8, char)>, mut z: [bool; 3], mut o: Own) { v.sort(); w.sort(); x.sort(); y.sort(); z.sort(); o.sort(); v[1..].sort(); }
fn d03(s: &mut [u8], t: &mut Vec<[u8; 2]>, mut f: Vec<Option<u8>>) { s.sort(); t.sort(); f.sort(); (&mut *s).sort(); }
fn d04(mut v: Vec<u8>, mut w: Vec<(u8, u8)>) { v.sort_by(|a, b| a.cmp(b)); v.sort_by(|a, b| b.cmp(a)); w.sort_by(|a, b| a.0.cmp(&b.0)); w.sort_by(|a, b| b.1.cmp(&a.1)); v.sort_unstable_by(|a, b| a.cmp(b)); v.sort_by(|a, b| a.cmp(&(b + 1))); }
fn d05(mut v: Vec<String>, mut w: Vec<(u8, String)>, mut f: Vec<f32>) { v.sort_by(|a, b| a.len().cmp(&b.len())); w.sort_by(|a, b| a.1.cmp(&b.1)); v.sort_by(|a, b| a.partial_cmp(b).unwrap()); f.sort_by(|a, b| a.total_cmp(b)); v.sort_by(|b, a| b.cmp(a)); v.sort_by(|a, b| a.abs_cmp(b)); }
trait AbsCmp { fn abs_cmp(&self, other: &Self) -> std::cmp::Ordering; }
impl AbsCmp for String { fn abs_cmp(&self, other: &Self) -> std::cmp::Ordering { self.len().cmp(&other.len()) } }
fn e01(v: Vec<u8>, m: &HashMap<u8, u8>, s: &HashSet<u8>, d: VecDeque<u8>, l: LinkedList<u8>, o: Own) { v.iter().count(); m.iter().count(); s.iter().count(); d.iter().count(); l.iter().count(); o.iter().count(); v[1..].iter().count(); }
fn e02(mut v: Vec<u8>, b: BinaryHeap<u8>, t: &BTreeSet<u8>, m: BTreeMap<u8, u8>) { v.iter_mut().count(); b.iter().count(); t.iter().count(); m.iter().count(); v.into_iter().count(); "a".chars().count(); }
fn e03(v: Vec<u8>, a: [u8; 3], n: usize) { v[2..].iter().next(); v[..].iter().next(); a.iter().next(); v.iter().next(); v[n..].iter().next(); v[1..3].iter().next(); a[1..].iter().next(); let mut i = v.iter(); i.next(); }
fn e04(v: Vec<u8>, d: VecDeque<u8>, a: [u8; 3], n: usize) { v.iter().nth(3); d.iter().nth(3); a.iter().nth(n); v[1..].iter().nth(1); "ab".chars().nth(1); v.iter().skip(1).nth(1); HashSet::<u8>::new().iter().nth(3); }
fn e05(mut v: Vec<u8>, s: &str) { v.iter_mut().nth(3); v.iter().nth(0); s.chars().nth(0); s.lines().nth(0); v.iter().map(|x| x + 1).nth(0); v.into_iter().nth(0); }
fn e06(v: Vec<u8>, s: &str, n: usize) { v.iter().skip(3).next(); v.iter().skip(n).next(); s.chars().skip(1).next(); v.iter().filter(|x| **x > 1).skip(2).next(); let mut i = v.iter().skip(1); i.next(); let mut j = v.iter(); j.skip(1).next(); }
fn e07(v: Vec<u8>) { v.iter().skip(0); v.iter().skip(0).count(); v.iter().skip(1); v.iter().skip(0u8 as usize); let mut i = v.iter(); i.by_ref().skip(0).next(); }
fn e08(v: Vec<u8>) { v.iter().step_by(0); v.iter().step_by(1); (0..3).step_by(0); v.iter().step_by(SIZE - 4); }
fn e09(v: Vec<u8>, a: [u8; 3]) { a.iter().take(4); a.iter().skip(5); a.iter().take(3); a.iter().skip(3); v.iter().skip(5); [1, 2].iter().take(3); std::iter::once(1).skip(2); std::iter::empty::<u8>().take(1); a.iter().map(|x| x).skip(9); }
fn f01(v: &Vec<u8>, a: &[u8; 3], m: &HashMap<u8, u8>, w: &mut Vec<u8>, s: &[u8]) { v.into_iter(); a.into_iter(); m.into_iter(); w.into_iter(); s.into_iter(); (&[1, 2]).into_iter(); (&mut *w).into_iter(); }
fn f02(v: &VecDeque<u8>, o: &Option<u8>, r: &Result<u8, u8>, b: &BTreeSet<u8>, l: &mut LinkedList<u8>, h: &BinaryHeap<u8>, x: &Box<[u8]>) { v.into_iter(); o.into_iter(); r.into_iter(); b.into_iter(); l.into_iter(); h.into_iter(); x.into_iter(); }
fn f03(v: Vec<u8>, w: Vec<&Vec<u8>>, c: Box<Vec<u8>>) { v.into_iter(); for x in w { x.into_iter().count(); } c.into_iter(); }
fn g01(v: Vec<u8>, a: &[u8], n: u8, s: &[String], t: &str) { v.iter().any(|x| *x == 1); v.iter().any(|x| x == &1); a.iter().any(|&x| x == n); a.iter().any(|x| *x == n + 1); s.iter().any(|x| x == t); a.iter().any(|x| *x > n); a.iter().any(|x| *x == *x); }
fn g02(d: VecDeque<u8>, a: [u8; 3], n: &u8, v: &Vec<(u8, u8)>, w: &[u8]) { d.iter().any(|x| *x == 1); a.iter().any(|x| x == n); v.iter().any(|x| x.0 == 1); w.iter().any(|x| { *x == 1 }); w.iter().any(|x| 1 == *x); w.iter().copied().any(|x| x == 1); !w.iter().any(|x| *x == 1); }
