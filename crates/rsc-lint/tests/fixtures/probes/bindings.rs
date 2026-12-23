//! A `match` with one arm, a `let` with such a `match`, and patterns that only ask for the variant.
#![warn(clippy::match_single_binding, clippy::infallible_destructuring_match, clippy::redundant_pattern_matching)]
#![allow(unused)]
use std::{net::IpAddr, task::Poll};
pub struct W(u8);
pub struct Two(u8, u8);
pub struct P {
    x: u8,
    y: u8,
}
pub struct Held {
    v: u8,
}
fn f() -> u8 {
    1
}
fn g(_: u8) {}
fn w() -> W {
    W(1)
}

pub fn single(a: u8, p: P, t: (u8, u8), b: bool) -> u8 {
    match a { x => g(x) }
    match f() { x => { g(x); g(x) } }
    match f() { _ => g(1) }
    match a { _ => g(1) }
    match (a, f()) { (x, y) => { g(x); g(y); } }
    match p { P { x, y } => { g(x); g(y); } };
    let _b = match f() { x => x + 1 };
    let _b = match f() { _ => 1 };
    let _b = match a { _ => 1 };
    let _b = match f() { _ if b => 1, _ => 2 };
    let _b: u16 = match f() { x => u16::from(x) };
    let Some(_b) = (match f() { x => Some(x) }) else { return 1 };
    let _b = 1 + match a { _ => 1 + 1 };
    let _b = 2 * match f() { x => x + 1 };
    let _b = Held { v: match f() { x => x + 1 } };
    let _b = [match f() { x => x + 1 }];
    let _b = if b { 1 } else { match f() { x => x + 1 } };
    let _b = || match f() { x => x + 1 };
    let mut c;
    c = match f() { x => x + 1 };
    c = match a { _ => 1 };
    g(c);
    match a { mut x => { x += 1; g(x) } }
    match a { ref x => g(*x) }
    match t { (x, _) => g(x) }
    match a { x => return x }
}
pub const fn constant(a: u8) -> u8 {
    match a { x => x + 1 }
}
static S: u8 = match constant(1) { x => x + 1 };

pub fn destructure(v: W, r: &W, two: Two) {
    let x = match v { W(i) => i };
    let W(y) = v else { return };
    let x = match w() { W(i) => i };
    let x = match w() { W(i) => i + 1 };
    let x = match two { Two(i, ..) => i };
    let x = match r { W(i) => i };
    let x = match r { &W(i) => i };
    let x = match W(1) { W(ref i) => *i };
    let x: u8 = match w() { W(i) => i };
    let mut x = match w() { W(i) => i };
}

pub fn only(o: Option<u8>, r: Result<u8, String>, p: Poll<u8>, a: IpAddr, mut i: std::vec::IntoIter<u8>, s: &Option<String>) {
    if let Some(_) = o {}
    if let None = o {}
    if let Ok(_) = r {}
    if let Err(_) = r {}
    if let Poll::Ready(_) = p {}
    if let Poll::Pending = p {}
    if let IpAddr::V4(_) = a {}
    if let Some(_) = s {}
    if let Some(_) = *s {}
    if let Some(_) = o.map(|x| x) && o.is_some() {}
    while let Some(_) = i.next() {}
    'a: while let Some(_) = i.next() {
        break 'a;
    }
    let _b = match o { Some(_) => true, None => false };
    let _b = match o { Some(_) => false, None => true };
    let _b = match o { Some(_) if a.is_ipv4() => true, _ => false };
    let _b = match o { Some(_) if a.is_ipv4() => false, _ => true };
    let _b = match r { Ok(_) => true, Err(_) => false };
    let _b = match &r { Ok(_) => true, _ => false };
    let _b = matches!(o, Some(_));
    let _b = matches!(o, None);
    let _b = matches!(o, Some(_) if a.is_ipv4());
    let _b = !matches!(r, Ok(_));
    let _b = 1 + u8::from(matches!(o, Some(_)));
    if let Some(_) = Some(String::new()).as_ref() {}
    if let true = o.is_some() {}
    let _b = matches!(o.is_some(), true);
}
