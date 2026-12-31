//! Compile these casts without execution. A null reference and a null function pointer are invalid values.
#![warn(clippy::eager_transmute, clippy::transmute_null_to_fn, clippy::transmuting_null)]
#![warn(clippy::unsound_collection_transmute, clippy::transmutes_expressible_as_ptr_casts, clippy::transmute_undefined_repr)]
#![allow(invalid_value, unnecessary_transmutes)]
use std::mem::transmute;
#[repr(u8)]
pub enum Bit { Off, On }
pub struct Pair(pub u16, pub u16);
pub unsafe fn convert(n: u8, bytes: Vec<u8>, ptr: *const u8, pair: Pair) {
    unsafe {
        let _ = transmute::<usize, fn()>(0);
        let _ = transmute::<*const u8, &u8>(std::ptr::null());
        let _ = transmute::<Vec<u8>, Vec<u32>>(bytes);
        let _ = transmute::<*const u8, usize>(ptr);
        let _ = transmute::<Pair, u32>(pair);
        let _ = (n < 2).then_some(transmute::<u8, Bit>(n));
        let _ = (n < 2).then(|| transmute::<u8, Bit>(n));
    }
}
// A nonzero pointer, a collection with the same element layout and a user function named null give no warning.
pub unsafe fn controls(bytes: Vec<u8>, p: *const u8) {
    fn null() -> *const u8 { std::ptr::dangling() }
    unsafe {
        let _ = transmute::<usize, fn()>(1);
        let _ = transmute::<*const u8, &u8>(p);
        let _ = transmute::<*const u8, &u8>(null());
        let _ = transmute::<Vec<u8>, Vec<i8>>(bytes);
    }
}
