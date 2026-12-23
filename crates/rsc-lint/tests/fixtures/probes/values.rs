//! Clones, conversions, pointers and locks: the type of the receiver decides the report.
#![warn(clippy::clone_on_ref_ptr, clippy::implicit_clone, clippy::manual_saturating_arithmetic)]
#![warn(clippy::mut_mutex_lock, clippy::new_ret_no_self, clippy::ptr_offset_by_literal)]
#![warn(clippy::ptr_offset_with_cast, clippy::readonly_write_lock, clippy::suspicious_to_owned)]
#![warn(clippy::swap_with_temporary, clippy::type_id_on_box, clippy::uninit_assumed_init, clippy::unit_hash)]
#![warn(clippy::unnecessary_fallible_conversions, clippy::unnecessary_min_or_max)]
#![warn(clippy::unnecessary_unwrap_unchecked, clippy::useless_asref, clippy::useless_nonzero_new_unchecked)]
#![warn(clippy::waker_clone_wake, clippy::zst_offset)]
#![allow(unused, invalid_value)]
use std::borrow::Cow;
use std::any::{Any, TypeId};
use std::hash::{Hash, Hasher};
use std::mem::MaybeUninit;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::{Mutex, RwLock};
use std::task::Waker;

fn clone(a: Vec<u32>, r: Rc<u8>, cow: Cow<'_,str>, w: &Waker) {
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
}
fn replace(mut v: u32, mut w: u32) {
    std::mem::swap(&mut v, &mut 0);
    std::mem::swap(&mut v, &mut w);
}
const THREE: NonZeroU32 = unsafe { NonZeroU32::new_unchecked(3) };
struct Point;
impl From<&std::process::ExitStatus> for Point { fn from(_: &std::process::ExitStatus) -> Self { Point } }
impl TryFrom<&std::process::Output> for Point { type Error = (); fn try_from(_: &std::process::Output) -> Result<Self, ()> { Err(()) } }
fn points(a: &std::process::Output, b: &std::process::ExitStatus) { let _ = Point::try_from(a); let _ = Point::try_from(b); }
