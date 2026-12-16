#![allow(unused)]
extern crate alloc;
use std::collections::BTreeMap;
use std::fmt::Write;
use alloc::fmt::Display;
use std::vec::Vec;
mod values { pub const A:u8=1; pub const B:u8=2; }
use values::*;
enum Color { Red, Blue }
use Color::*;
mod inner { pub(crate) struct Hidden; pub struct Visible; }
struct Point;
impl Point { fn new()->Point { Point } fn ok()->Self { Self } }
fn example(){ let _=A+B; let _=(Red,Blue); let _=std::collections::hash_map::DefaultHasher::new(); }
fn name(s:&mut String){s.write_str("ok").unwrap();}
