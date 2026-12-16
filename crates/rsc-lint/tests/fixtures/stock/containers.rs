#![allow(unused)]
use std::collections::{HashMap, BinaryHeap};
fn containers(mut a: Vec<u32>, mut b: Vec<u32>, slice: &[u32], m: &HashMap<u32,u32>, i: usize) {
    let _ = slice.chunks_exact(4);
    let _ = slice.chunks_exact(i);
    let _ = a.drain(..);
    let _ = a.drain(1..);
    a.truncate(0);
    a.truncate(2);
    a.resize(0, 1);
    a.resize(1, 0);
    let _ = a.drain(..).collect::<Vec<_>>();
    let _ = a.drain(..).collect::<BinaryHeap<_>>();
    a.extend(b.drain(..));
    a.extend(b.drain(1..));
    let _ = slice.get(i).unwrap();
    let _ = slice.get(i);
    let _ = slice.first().is_some();
    let _ = slice.first();
    let _ = m.get(&1).is_some();
    let _ = m.get(&1);
    a.sort();
    a.sort_unstable();
    a.sort_by(|x, y| x.cmp(y));
    a.sort_by_key(|x| *x);
    let _ = [1, 2].is_empty();
    let _ = slice.is_empty();
    let _ = a.as_slice().len();
    let _ = a.as_slice().iter();
    let _ = a.as_slice();
}
fn full(mut v: Vec<u8>, map: HashMap<u8, u8>) {
    v.drain(..);
    v.drain(1..);
    let _ = map.get(&2).is_some();
    let _ = map.contains_key(&2);
}
