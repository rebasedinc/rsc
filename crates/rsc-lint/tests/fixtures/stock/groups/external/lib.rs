#![feature(rustc_private)]
#![allow(unused)]
extern crate regex;
extern crate serde;
extern crate serde_derive;
use regex::Regex;
fn check(){
    let _=Regex::new("[");
    let _=Regex::new("word");
    let _=Regex::new("[a-z]+");
    for _ in 0..3 { let _=Regex::new("a+b"); }
}
struct Read;
impl<'de> serde::de::Visitor<'de> for Read {
    type Value=();
    fn expecting(&self,_:&mut std::fmt::Formatter)->std::fmt::Result { Ok(()) }
    fn visit_string<E>(self,_:String)->Result<(),E> where E:serde::de::Error{Ok(())}
}
#[derive(serde_derive::Deserialize)]
struct Guarded;
impl Guarded { unsafe fn build()->Self {Self} }
#[derive(serde_derive::Deserialize)]
struct Safe;
impl Safe { fn build()->Self {Self} }
