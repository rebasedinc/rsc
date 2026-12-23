//! An edit of a manual combinator needs the type of the matched value.
#![warn(clippy::manual_filter, clippy::manual_map, clippy::partialeq_to_none)]
#![allow(unused)]
mod token {
pub trait Raw { type Token; fn try_lock(&self) -> Option<Self::Token>; }
pub struct Mutex<R> { raw: R, data: u8 }
pub struct Guard<'a, R: Raw> { m: &'a Mutex<R>, t: R::Token }
pub struct Plain { t: u8 }
fn free(_: u8) -> u8 { 0 }
impl<R: Raw> Mutex<R> {
    fn make(&self, t: R::Token) -> Guard<'_, R> { Guard { m: self, t } }
    fn small(&self, _t: R::Token) -> u8 { 1 }
    fn short(&self, t: u8) -> Plain { Plain { t } }
    fn word(&self) -> Option<u8> { None }
    pub fn a01(&self) -> Option<Guard<'_, R>> {
        if let Some(guard) = self.raw.try_lock() { Some(self.make(guard)) } else { None }
    }
    pub fn a02(&self) -> Option<u8> {
        if let Some(guard) = self.raw.try_lock() { Some(self.small(guard)) } else { None }
    }
    pub fn a03(&self) -> Option<Plain> {
        if let Some(guard) = self.word() { Some(self.short(guard)) } else { None }
    }
    pub fn a04(&self) -> Option<Plain> {
        if let Some(guard) = self.word() { Some(Plain { t: guard }) } else { None }
    }
    pub fn a05(&self, w: Option<u8>) -> Option<Plain> {
        if let Some(guard) = w { Some(self.short(guard)) } else { None }
    }
    pub fn a06(&self) -> Option<R::Token> where R::Token: Clone {
        if let Some(guard) = self.raw.try_lock() { Some(guard.clone()) } else { None }
    }
    pub fn a07(&self) -> Option<(u8, R::Token)> {
        if let Some(guard) = self.raw.try_lock() { Some((1, guard)) } else { None }
    }
}
}
mod guard {
use std::marker::PhantomData;
pub trait Raw { type Token; fn try_lock(&self) -> Option<Self::Token>; }
pub struct Mutex<R, T: ?Sized> { raw: R, data: T }
pub struct Guard<'a, R: Raw, T: ?Sized> { m: &'a Mutex<R, T>, t: R::Token, p: PhantomData<R> }
impl<R: Raw, T: ?Sized> Mutex<R, T> {
    unsafe fn make(&self, t: R::Token) -> Guard<'_, R, T> { Guard { m: self, t, p: PhantomData } }
    pub fn a01(&self) -> Option<Guard<'_, R, T>> {
        if let Some(guard) = self.raw.try_lock() {
            Some(unsafe { self.make(guard) })
        } else {
            None
        }
    }
    pub fn a02(&self) -> Option<Guard<'_, R, T>> {
        match self.raw.try_lock() {
            Some(guard) => Some(unsafe { self.make(guard) }),
            None => None,
        }
    }
}
}

fn n01() { let mut t = None; while t == None { t = Some(1); } }
fn n02(b: bool) { let t = if b { None } else { Some(3u8) }; if t == None {} }
fn n03(b: bool) { let t = match b { true => None, false => Some(3u8) }; if t != None {} }
fn n04() { let t: Option<u8> = None; if None == t {} }
fn n05() { let mut t = None; t = Some(String::new()); if t == None {} let n = t.unwrap(); }
fn n06() { let t = Some(3); if t == None {} }
struct W(Option<u8>);
impl PartialEq<Option<u8>> for W { fn eq(&self, o: &Option<u8>) -> bool { self.0 == *o } }
fn n07(w: W) { if w == None {} }
fn even(n: u8) -> bool { n % 2 == 0 }
fn kept(a: Option<u8>) -> Option<u8> { match a { Some(x) => if even(x) { Some(x) } else { None }, None => None } }
fn kept_mut(a: Option<u8>) -> Option<u8> { match a { Some(mut x) => if even(x) { Some(x) } else { None }, None => None } }
