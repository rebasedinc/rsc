#![allow(unused, unnecessary_transmutes, invalid_value, integer_to_ptr_transmutes)]
use std::mem::transmute;
use std::num::NonZeroU32;

fn bits(a: u8, n: u32, p: *const u8, data: &[u8], v: Vec<u8>, f: f32, i: usize) {
    unsafe {
        let _ = transmute::<u8, bool>(a);
        let _ = transmute::<u32, NonZeroU32>(n);
        let _ = transmute::<u32, u32>(n);
        let _ = transmute::<*const u8, *const i8>(p);
        let _ = transmute::<*const u8, &u8>(p);
        let _ = transmute::<&[u8], &str>(data);
        let _ = transmute::<usize, fn()>(0);
        let _ = transmute::<usize, &u8>(0);
        let _ = transmute::<*const u8, usize>(p);
        let _ = transmute::<usize, *const u8>(i);
        let _ = transmute::<Vec<u8>, Vec<u32>>(v);
        let _ = transmute::<f32, u32>(f);
        let _: i32 = transmute(n);
        let _ = transmute::<u32, i32>(n);
        let _ = transmute::<u32, [u8; 4]>(n);
    }
}

#[repr(transparent)]
struct Word(usize);
struct Pair(u16, u16);
#[repr(u8)]
enum Bit { Off, On }
fn take(_: i32) {}
fn more(p: *const Word, d: f64, n: u32, pair: Pair, x: u8) {
    unsafe {
        let _ = transmute::<*const Word, Word>(p);
        let _ = transmute::<f64, *const u8>(d);
        let _ = transmute::<*const u8, &u8>(std::ptr::null());
        let _ = transmute::<Pair, u32>(pair);
        take(transmute(n));
        let _ = (x < 2).then_some(transmute::<u8, Bit>(x));
        let _ = (x < 2).then(|| transmute::<u8, Bit>(x));
    }
}
