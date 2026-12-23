//! Vector, slice and heap methods. A partial range and a kept element stay silent.
#![warn(clippy::clear_with_drain, clippy::const_is_empty, clippy::drain_collect, clippy::extend_with_drain)]
#![warn(clippy::get_unwrap, clippy::iter_with_drain, clippy::manual_clear, clippy::stable_sort_primitive)]
#![warn(clippy::unnecessary_as_slice, clippy::unnecessary_sort_by, clippy::vec_resize_to_zero)]
#![allow(unused)]
use std::collections::BinaryHeap;
fn containers(mut a: Vec<u32>, mut b: Vec<u32>, slice: &[u32], i: usize) {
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
fn full(mut v: Vec<u8>) {
    v.drain(..);
    v.drain(1..);
}
