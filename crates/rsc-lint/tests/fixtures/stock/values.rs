#![allow(unused, invalid_value)]
use std::borrow::Cow;
use std::any::{Any, TypeId};
use std::hash::{Hash, Hasher};
use std::mem::MaybeUninit;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Mutex, RwLock};
use std::task::Waker;

fn clone(n: u32, a: Vec<u32>, owned: String, r: Rc<u8>, cow: Cow<'_,str>, w: &Waker) {
    let _ = n.clone();
    let _ = owned.clone();
    let _ = r.clone();
    let _ = Rc::clone(&r);
    let _ = a.to_vec();
    let _: &Vec<u32> = a.as_ref();
    let _ = cow.to_owned();
    let _ = cow.clone();
    w.clone().wake();
    w.wake_by_ref();
}
fn numbers(n: u32, b: u8, s: &str, data: &[u8], amount: u32) {
    let _ = n.checked_add(1).unwrap_or(u32::MAX);
    let _ = n.checked_add(1).unwrap_or(3);
    let _ = n.min(u32::MAX);
    let _ = n.min(7);
    let _: u32 = b.try_into().unwrap();
    let _: u8 = n.try_into().unwrap();
    let _: &str = s.as_ref();
    let _ = unsafe { NonZeroU32::new_unchecked(3) };
    let _ = unsafe { NonZeroU32::new_unchecked(amount) };
    let _ = unsafe { std::str::from_utf8(b"ok").unwrap_unchecked() };
    let _ = unsafe { std::str::from_utf8(data).unwrap_unchecked() };
}
fn memory(p: *const u8, q: *const (), n: usize, value: Box<dyn Any>, h: &mut impl Hasher) {
    let _ = unsafe { p.offset(2) };
    let _ = unsafe { p.offset(n as isize) };
    let _ = unsafe { p.add(n) };
    let _ = unsafe { q.add(n) };
    let _ = value.type_id();
    let _ = (*value).type_id();
    ().hash(h);
    1u32.hash(h);
    let _ = unsafe { MaybeUninit::<u32>::uninit().assume_init() };
    let _ = unsafe { MaybeUninit::new(1u32).assume_init() };
}
fn locks(lock: &mut Mutex<u32>, rw: &RwLock<u32>) {
    let _g = lock.lock().unwrap();
    let guard = rw.write().unwrap();
    let _ = *guard;
}
pub struct Record(String);
impl Record {
    pub fn new() -> u32 { 0 }
    pub fn is_valid(self) -> bool { true }
    pub fn is_empty(&self) -> bool { false }
    pub fn next(&mut self) -> Option<u32> { None }
}
fn replace(mut v: u32, mut w: u32) {
    std::mem::swap(&mut v, &mut 0);
    std::mem::swap(&mut v, &mut w);
}
const THREE: NonZeroU32 = unsafe { NonZeroU32::new_unchecked(3) };
impl Record {
    pub fn from_number(self) -> u32 { 0 }
    pub fn from_text(s: String) -> Self { Self(s) }
}
impl Record {
    fn from_code(self) -> u32 { 0 }
    fn from_name(s: String) -> Self { Self(s) }
}
