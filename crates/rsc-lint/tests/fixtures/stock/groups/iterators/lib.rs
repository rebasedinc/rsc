#![allow(unused)]
use std::collections::HashMap;
use std::hash::{Hash,BuildHasher,Hasher};
#[derive(Copy,Clone)]
struct Counter;
impl Iterator for Counter{type Item=u8;fn next(&mut self)->Option<u8>{None}}
#[derive(Hash)]
struct Key(String);
impl std::borrow::Borrow<str> for Key{fn borrow(&self)->&str{&self.0}}
impl std::borrow::Borrow<[u8]> for Key{fn borrow(&self)->&[u8]{self.0.as_bytes()}}
pub fn map(m:&HashMap<u8,u8>){for _ in m {} }
pub struct Values(Vec<u8>);
impl<'a> IntoIterator for &'a Values {
    type Item=&'a u8;
    type IntoIter=std::slice::Iter<'a,u8>;
    fn into_iter(self)->Self::IntoIter{self.0.iter()}
}
pub struct Rows(Vec<u8>);
impl Rows{pub fn iter(&self)->std::slice::Iter<'_,u8>{self.0.iter()}}
struct Wrong;
impl Wrong{fn iter(&self)->u8{4}}
fn hash<S:BuildHasher>(s:&S,key:u32)->u64{
    let mut h=s.build_hasher();
    key.hash(&mut h);
    h.finish()
}
fn run(){
    let _=std::iter::Empty::<usize>::default();
    let _=std::iter::empty::<usize>();
    let mut it=(0..4).peekable();
    let _=it.next();
    (0..5).for_each(|n|println!("{n}"));
    let _=(0..).count();
    let _=(0..).take(3).count();
    let _=(0..).take_while(|_|true).count();
}
fn display(v:Vec<u32>){v.iter().for_each(|x|{println!("{x}");});}
