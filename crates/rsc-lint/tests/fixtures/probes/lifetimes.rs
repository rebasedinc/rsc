//! Lifetimes that elision gives, with types that hide a lifetime.
#![warn(clippy::elidable_lifetime_names, clippy::extra_unused_lifetimes, clippy::needless_lifetimes)]
#![allow(unused, mismatched_lifetime_syntaxes, dyn_drop)]
use std::any::Any;
use std::borrow::Cow;
use std::fmt::Formatter;
trait With<'a> {}
trait Plain {
    fn x(&self) -> u8 {
        1
    }
}
trait Generic<T> {}
struct Hidden<'a>(&'a u8);
struct Open(u8);
type Alias<'a> = Hidden<'a>;
type Whole = Hidden<'static>;
mod inner {
    pub struct Deep<'a>(pub &'a u8);
    pub struct Flat(pub u8);
    pub trait Lt<'a> {}
    pub trait No {}
}
use inner::{Deep, Flat, Lt, No};
fn a1<'a>(x: &'a dyn With) -> &'a str { "" }
fn a2<'a>(x: &'a dyn Plain) -> &'a str { "" }
fn a3<'a>(x: &'a dyn Drop) -> &'a str { "" }
fn a4<'a>(x: &'a dyn Any) -> &'a str { "" }
fn a5<'a>(x: &'a dyn std::error::Error) -> &'a str { "" }
fn a6<'a>(x: &'a (dyn std::error::Error + Send)) -> &'a str { "" }
fn a7<'a>(x: &'a dyn Lt) -> &'a str { "" }
fn a8<'a>(x: &'a dyn No) -> &'a str { "" }
fn a9<'a>(x: &'a dyn inner::No) -> &'a str { "" }
fn b1<'a>(x: &'a Hidden) -> &'a str { "" }
fn b2<'a>(x: &'a Open) -> &'a str { "" }
fn b3<'a>(x: &'a Alias) -> &'a str { "" }
fn b4<'a>(x: &'a Whole) -> &'a str { "" }
fn b5<'a>(x: &'a Deep) -> &'a str { "" }
fn b6<'a>(x: &'a Flat) -> &'a str { "" }
fn b7<'a>(x: &'a inner::Flat) -> &'a str { "" }
fn b8<'a>(x: &'a inner::Deep) -> &'a str { "" }
fn c1<'a>(x: &'a Formatter) -> &'a str { "" }
fn c2<'a>(x: &'a Cow<str>) -> &'a str { "" }
fn c3<'a>(x: &'a std::path::Path) -> &'a str { "" }
fn c4<'a>(x: &'a Vec<Option<Box<u8>>>) -> &'a str { "" }
fn d1<'a, T: Iterator>(x: &'a T, y: T::Item) -> &'a str { "" }
fn d2<'a, T>(x: &'a T) -> &'a T { x }
fn d3<'a>(x: &'a impl With<'a>) -> &'a str { "" }
fn d4<'a>(x: &'a impl Plain) -> &'a str { "" }
fn d5<'a>(x: &'a dyn Generic<u8>) -> &'a str { "" }
fn d6<'a>(x: &'a dyn Generic<Hidden>) -> &'a str { "" }
fn d7<'a>(x: &'a dyn Fn(u8) -> u8) -> &'a str { "" }
fn d8<'a>(x: &'a dyn Fn(&dyn With) -> u8) -> &'a str { "" }
fn d9<'a>(x: &'a mut dyn Iterator<Item = u8>) -> &'a str { "" }
struct Own<T>(T);
impl<T> Own<T> {
    fn e1<'a>(&'a self) -> &'a T { &self.0 }
    fn e2<'a>(&self, x: &'a T) -> &'a T { x }
    fn e3<'a>(x: &'a T) -> &'a T { x }
    fn e4<'a>(x: &'a Self) -> &'a T { &x.0 }
}
impl<T: Iterator> Iterator for Own<T> {
    type Item = T::Item;
    fn next(&mut self) -> Option<Self::Item> { None }
}
trait Assoc {
    type Out;
    fn f1<'a>(x: &'a Self::Out) -> &'a u8;
    fn f2<'a>(x: &'a Self) -> &'a Self::Out;
}
fn g1<'a>(x: &'a dyn With<'static>) -> &'a str { "" }
fn g2<'a>(x: &'a dyn With<'_>) -> &'a str { "" }
fn g3<'a>(x: &'a (dyn Plain + 'static)) -> &'a str { "" }
fn g4<'a>(x: &'a dyn for<'b> With<'b>) -> &'a str { "" }
fn outer() {
    fn local<'a>(x: &'a Open) -> &'a str { "" }
}
unsafe extern "C" { fn z01<'a>(x: u8); fn z02<'a>(x: &'a u8); }
fn z03<'a>(x: u8) { z04(x); }
fn z04(x: u8) {}
