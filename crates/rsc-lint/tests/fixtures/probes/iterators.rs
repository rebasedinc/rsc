//! `next` in the head of a `for` loop, by the trait of the iterator.
#![warn(clippy::iter_next_loop, clippy::explicit_counter_loop, clippy::unused_enumerate_index)]
#![allow(unused, deprecated, for_loops_over_fallibles)]
fn see(x: u8) {}
fn a01(mut it: impl Iterator<Item = u8>) { for x in it.next() { see(x); } }
fn a02<I: Iterator<Item = u8>>(mut it: I) { for x in it.next() { see(x); } }
fn a03<I>(mut it: I) where I: DoubleEndedIterator<Item = u8> { for x in it.next() { see(x); } }
fn a04(it: &mut dyn Iterator<Item = u8>) { for x in it.next() { see(x); } }
fn a05(mut it: Box<dyn Iterator<Item = u8>>) { for x in it.next() { see(x); } }
fn a06<I: std::iter::Iterator<Item = u8>>(mut it: I) { for x in it.next() { see(x); } }
fn a07(it: impl Iterator<Item = u8>) { for (_, x) in it.enumerate() { see(x); } }
fn a08<I: ExactSizeIterator<Item = u8>>(it: I) { for (_, x) in it.enumerate() { see(x); } }
mod own {
    pub trait Iterator { fn next(&mut self) -> Option<u8>; }
    pub fn b01(mut it: impl Iterator) { for x in it.next() { super::see(x); } }
    pub fn b02<I: Iterator>(mut it: I) { for x in it.next() { super::see(x); } }
}
trait Ext: Iterator<Item = u8> { fn b03(mut self) where Self: Sized { for x in self.next() { see(x); } } }
struct It;
impl It { fn next(&mut self) -> Option<u8> { None } }
fn b04(mut it: It) { for x in it.next() { see(x); } }
struct Row { x: u8, n: usize }
fn c01(v: &[u8]) -> Row { let mut n = 0; for x in v { see(*x); n += 1; } Row { x: 1, n } }
fn c02(v: &[u8]) { let mut n = 0; for x in v { see(n); n += 1; } }
fn c03(v: &[u8]) { let mut n = 0; for x in v { see(n); if *x == 1 { continue; } n += 1; } }
