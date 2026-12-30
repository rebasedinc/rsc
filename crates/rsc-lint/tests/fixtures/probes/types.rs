//! Types that a simpler type can replace, in fields and in signatures.
#![warn(clippy::borrowed_box, clippy::box_collection, clippy::linkedlist, clippy::mut_mut, clippy::option_option)]
#![warn(clippy::owned_cow, clippy::ptr_arg, clippy::rc_buffer, clippy::rc_mutex, clippy::redundant_allocation)]
#![warn(clippy::ref_option, clippy::ref_option_ref, clippy::result_unit_err, clippy::type_complexity, clippy::large_enum_variant)]
#![allow(unused)]
use std::borrow::Cow;
use std::collections::LinkedList;
use std::rc::Rc;
use std::sync::{Mutex, Arc};

struct Storage<'a> {
    boxed: Box<Vec<u8>>,
    nested: Option<Option<u8>>,
    list: LinkedList<u32>,
    buffer: Rc<String>,
    locked: Rc<Mutex<u32>>,
    redundant: Box<Box<u8>>,
    owned: Cow<'a, String>,
    small: Vec<Box<u8>>,
    reference: &'a Box<u32>,
    double: &'a mut &'a mut u32,
    input: &'a Option<&'a u8>,
    plain: Box<u8>,
    flat: Option<u32>,
    shared: Arc<Mutex<u32>>,
    text: Cow<'a, str>,
    large: Vec<Box<[u8; 4096]>>,
    value: &'a u32,
    single: &'a mut u32,
    deep: Vec<Vec<Vec<Vec<Vec<Vec<u8>>>>>>,
    normal: Mutex<String>,
}

pub fn read(v: &Vec<u8>, o: &Option<u8>, f: &Box<u32>) -> Result<u8, ()> { Err(()) }
pub fn valid(v: &[u8], o: Option<&u8>, f: &u32) -> Result<u8, String> { Ok(1) }
pub struct Exported {
    pub buffer: Rc<String>,
    pub nested: Option<Option<u32>>,
}
fn private(o: &Option<u8>) {}

// A `&Vec` stays when the body uses it as a `Vec`: in a loop, as an argument or as a field value.
fn indexed(v: &Vec<u8>) -> usize { v[0] as usize + v.len() }
fn looped(v: &Vec<u8>) { for x in v { take(x); } }
fn passed(v: &Vec<u8>) { take(v); }
fn stored(v: &Vec<u8>) -> Held<'_> { Held { t: v } }
fn methods(v: &Vec<&str>) -> usize { v.len() + v.iter().count() }
fn length(v: &Vec<&str>) -> usize { v.len() }
fn bound(v: &Vec<Tok>) -> usize { v.iter().count() }
fn take<T>(_: T) {}
struct Held<'a> { t: &'a Vec<u8> }
struct Tok<'a>(&'a u8);

// Only a function pointer of the Rust ABI counts as a complex type.
struct Pointers {
    foreign: Option<extern "C" fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>,
    native: Option<fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>,
}

// Only the declaration sets the trait signature. An alias and an opaque async return do not expose their parts.
type Complex = Vec<Vec<Box<(u32, u32, u32, u32)>>>;
trait Events {
    fn next(f: Option<&dyn Fn(&[u8]) -> usize>) -> Result<(Option<Vec<u8>>, Option<u8>, usize), String>;
}
impl Events for () {
    fn next(f: Option<&dyn Fn(&[u8]) -> usize>) -> Result<(Option<Vec<u8>>, Option<u8>, usize), String> { todo!() }
}
fn callback(x: Option<&dyn Fn(&'static [u8]) -> usize>, y: Option<&dyn Fn(/* & */ [u8; 10]) -> usize>) {
    let f: Option<&dyn Fn(&[u8])> = None;
}
async fn opaque() -> Vec<Vec<Box<(u32, u32, u32, u32)>>> { todo!() }
fn projected<S: Iterator>() -> (S, Option<(S::Item, S::Item)>) { todo!() }
// The comma adds a tuple. Parentheses alone gave a false warning on a borrowed callback.
fn callbacks<'a, T>(one: &mut (dyn FnMut(&mut T, T) -> T + 'a), tuple: &mut (dyn FnMut(&mut T, T) -> T + 'a,)) {}
// Counting both uses of `impl` as parameters hid a complex return type in ordered-stream.
fn input<S: Iterator, K>(_: (S, impl Fn(S::Item) -> (K, S::Item), K)) {}
fn output<S: Iterator, K: Default>(s: S) -> (S, impl Fn(S::Item) -> (K, S::Item), K) {
    (s, |x| (K::default(), x), K::default())
}
// An associated name is not a type. Counting Item added a false warning on the first return type.
fn chunks(b: &[u8]) -> Option<(&[u8], &[u8], impl Iterator<Item = &[u8]>)> {
    Some((b, b, std::iter::once(b)))
}
fn tagged(b: &[u8]) -> Option<(&[u8], &[u8], u8, impl Iterator<Item = &[u8]>)> {
    Some((b, b, 1, std::iter::once(b)))
}
// Count the sizes of all active fields of each variant. Equal sizes and exact threshold gaps are silent.
enum Unequal { Data([u32; 51]), Tag(i16) }
enum Boundary { Data([u32; 51]), Tag(i32) }
enum Equal { Data([u32; 64]), Tag([u8; 256]) }
enum Together { Data([u16; 64], [i32; 32]), Empty }
enum Inactive { Data([u32; 51]), Tag(i16, #[cfg(any())] i64) }
#[derive(Clone, Copy)]
enum Copied { Data([i64; 30]), Empty }
mod renamed { type u32 = (); enum Small { Data([u32; 51]), Empty } }
