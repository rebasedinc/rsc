//! The rules on a `match` or an `if let` that a method of `Option` or `Result` replaces.
#![warn(clippy::manual_unwrap_or, clippy::manual_unwrap_or_default, clippy::manual_ok_err, clippy::try_err)]
#![warn(clippy::manual_map, clippy::manual_filter, clippy::match_single_binding, clippy::infallible_destructuring_match)]
#![allow(unused)]
use std::{collections::HashMap, task::Poll};
#[derive(Clone, Copy, Default)]
pub struct D(u8);
pub struct New(u8);
impl New {
    pub fn new() -> Self {
        Self(0)
    }
}
impl Default for New {
    fn default() -> Self {
        Self::new()
    }
}
pub struct Other(u8);
impl Other {
    pub fn new() -> Self {
        Self(1)
    }
}
impl Default for Other {
    fn default() -> Self {
        Self(0)
    }
}
pub struct Held {
    r: Result<String, u8>,
    o: Option<u8>,
}
fn text() -> Option<String> {
    None
}
fn result() -> Result<u8, String> {
    Ok(1)
}
const ONE: u8 = 1;

pub fn or(o: Option<u8>, r: Result<u8, u8>, s: Option<&str>, b: bool, p: &Option<u8>, h: &Held, mut q: Option<u8>) {
    let _a = match o { Some(x) => x, None => 1 };
    let _a = match o { None => 1, Some(x) => x };
    let _a = match o { Some(x) => x, _ => 1 };
    let _a = match o { Some(x) => { x } None => { 1 } };
    let _a = match o { Some(x) => x, None => ONE };
    let _a = match o { Some(x) => x, None => 1 + 2 };
    let _a = match o { Some(x) => x, None => u8::from(b) };
    let _a = match o { Some(x) => x, None => return };
    let _a = match o { Some(x) if b => x, _ => 1 };
    let _a = match o { Some(x @ 2..) => x, _ => 1 };
    let _a = match o { Some(mut x) => x, None => 1 };
    let _a = match o { Some(ref x) => *x, None => 1 };
    let _a = match r { Ok(x) => x, Err(_) => 1 };
    let _a = match r { Ok(x) => x, Err(e) => e };
    let _a = match r { Err(x) => x, Ok(_) => 1 };
    let _a = match r { Ok(x) => x, Err(1) => 1, Err(_) => 2 };
    let _a = match s { Some(x) => x, None => "a" };
    let _a: &[u8] = match Some(&[1, 2]) { Some(x) => x, None => &[1, 3] };
    let _a = match h.o { Some(x) => x, None => 1 };
    let _a = match p { Some(x) => x, None => &1 };
    let _a = match *p { Some(x) => x, None => 1 };
    let _a = if let Some(x) = o { x } else { 1 };
    let _a = if b { 2 } else if let Some(x) = o { x } else { 1 };
    let _a = if let Some(x) = o { x } else if b { 1 } else { 2 };
    let _a = match text() { Some(x) => x, None => String::from("a") };
    let _a = match o {
        // A comment.
        Some(x) => x,
        None => 1,
    };
    let _a = match text() { Some(x) => x, None => { format!("a") } };
    let _a = match -(1i8) { x => x };
    let t = result();
    let _a = match t { Ok(x) => x, Err(_) => 1 };
    let t = result();
    let _a = match t { Ok(x) => x, Err(_) => 1 };
    drop(t);
}
pub const fn or_const(o: Option<u8>) -> u8 {
    match o { Some(x) => x, None => 1 }
}

pub fn default(o: Option<u8>, r: Result<u8, u8>, b: bool, h: Held, m: &HashMap<u8, Vec<u8>>) {
    let _a = match o { Some(x) => x, None => 0 };
    let _a = if let Some(x) = o { x } else { 0 };
    let _a = if b { 1 } else if let Some(x) = o { x } else { 0 };
    let _a = match r { Ok(x) => x, Err(_) => 0 };
    let _a = match Some(b) { Some(x) => x, None => false };
    let _a = match text() { Some(x) => x, None => String::new() };
    let _a = match text() { Some(x) => x, None => String::from("") };
    let _a = match text() { Some(x) => x, None => String::default() };
    let _a = match text() { Some(x) => x, None => Default::default() };
    let _a = match text() { Some(x) => x, None => "".to_string() };
    let _a = match Some(vec![1u8]) { Some(x) => x, None => Vec::new() };
    let _a = match Some(vec![1u8]) { Some(x) => x, None => vec![] };
    let _a = match Some(D(1)) { Some(x) => x, None => D::default() };
    let _a = match Some(D(1)) { Some(x) => x, None => D(0) };
    let _a = match Some(New(1)) { Some(x) => x, None => New::new() };
    let _a = match Some(Other(1)) { Some(x) => x, None => Other::new() };
    let _a = match Some((1u8, b)) { Some(x) => x, None => (0, false) };
    let _a = match Some([1u8; 2]) { Some(x) => x, None => [0; 2] };
    let _a = match Some([1u8; 40]) { Some(x) => x, None => [0; 40] };
    let _a = match Some(o) { Some(x) => x, None => None };
    let _a = match None { Some(x) => x, None => 0u8 };
    let _a = match "a".parse() { Ok(x) => x, Err(_) => 0u8 };
    let _a = match o {
        Some(x) => x,
        // A comment.
        None => 0,
    };
    let _a: &[u8] = match m.get(&1) { Some(x) => x, None => &[] };
    let _a = match h.r { Ok(x) => x, Err(_) => String::new() };
    #[allow(clippy::manual_unwrap_or_default)]
    let _a = match o { Some(x) => x, None => 0 };
}

pub fn ok(r: Result<u8, u8>, p: &Result<u8, u8>, b: bool, h: &Held, m: &mut Result<String, u8>) -> Option<u8> {
    let _a = match r { Ok(x) => Some(x), Err(_) => None };
    let _a = match r { Err(x) => Some(x), Ok(_) => None };
    let _a = match r { Err(_) => None, Ok(x) => Some(x) };
    let _a = match r { Ok(x) => Some(x), _ => None };
    let _a = match r { Ok(x) => Some(x), e => None };
    let _a = match r { Ok(x) => Some(x), Err(1) => None, Err(_) => None };
    let _a = match r { Ok(x) => Some(x + 1), Err(_) => None };
    let _a = match r { Ok(mut x) => Some(x), Err(_) => None };
    let _a: Option<&u8> = match p { Ok(x) => Some(x), Err(_) => None };
    let _a: Option<&u8> = match &r { Ok(x) => Some(x), Err(_) => None };
    let _a: Option<&String> = match &h.r { Ok(x) => Some(x), Err(_) => None };
    let _a: Option<&mut String> = match m { Ok(x) => Some(x), Err(_) => None };
    let _a = if let Ok(x) = r { Some(x) } else { None };
    let _a = if b { None } else if let Ok(x) = r { Some(x) } else { None };
    let _a = match r {
        // A comment.
        Ok(x) => Some(x),
        Err(_) => None,
    };
    let t: Result<String, u8> = Ok(String::new());
    let _a = match t { Ok(x) => Some(x), Err(_) => None };
    let t: Result<Box<u8>, u8> = Ok(Box::new(1));
    let _a: Option<Box<dyn std::fmt::Debug>> = match t { Ok(x) => Some(x), Err(_) => None };
    match r { Ok(x) => Some(x), Err(_) => None }
}
pub fn moved() -> (Option<u8>, bool) {
    let t = result();
    let a = match t { Err(_) => None, Ok(x) => Some(x) };
    (a, t.is_ok())
}

pub fn tried(b: bool, n: u8) -> Result<u8, u8> {
    if b { Err(1)?; }
    if b { Err(n)?; }
    if b { return Err(n)?; }
    let f = |x: u8| -> Result<u8, u16> { Err(x)? };
    let g = || { Err(n)?; Ok::<u8, u8>(1) };
    let _a = async { Err(n)?; Ok::<u8, u8>(1) };
    if b { Err::<u8, _>(n)?; }
    result().map_err(|_| 1)?;
    Ok(1)
}
pub fn into(n: u8) -> Result<u8, u16> {
    Err(n)?
}
pub fn poll(n: u8) -> Poll<Result<u8, u8>> {
    Err(n)?;
    Poll::Pending
}
pub fn poll_option(n: u8) -> Poll<Option<Result<u8, u8>>> {
    Err(n)?;
    Poll::Pending
}
pub fn boxed() -> Result<u8, Box<dyn std::error::Error>> {
    Err("a")?
}

const TABLE: [Option<u8>; 1] = [match Some(1u8) { Some(x) => Some(x + 1), None => None }];
pub fn maps(o: Option<u8>) {
    let _a = match o { Some(x) => Some(x + 1), None => None };
    let _a = match o { Some(x) => if x > 1 { Some(x) } else { None }, None => None };
    const A: Option<u8> = match Some(1u8) { Some(x) => Some(x + 1), None => None };
    const B: Option<u8> = match Some(1u8) { Some(x) => if x > 1 { Some(x) } else { None }, None => None };
}
