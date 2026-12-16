#![allow(unused)]
pub struct Empty {}
pub enum Never {}
pub enum Choice { A{}, B(), C }
pub enum Status { StateOpen, StateClosed, StateReady }
pub struct Options { pub set_first:bool, pub set_last:bool, pub set_index:bool, pub set_flag:bool }
pub struct Data { pub _data:u8, pub other:u8 }
pub struct URL;
pub struct Url;
pub trait Read { #[inline] fn read(&self); }
pub mod inner {
    pub mod inner { pub fn ok() {} }
    pub struct InnerRecord;
}
impl Drop for Empty { fn drop(&mut self){} }
impl Data {
    pub fn len(&self)->usize { 1 }
}
impl Data {
    pub fn other(&self)->u8 {self.other}
}
pub struct New;
impl New { pub fn new()->Self { New } }
pub struct Flag { value:bool }
impl Default for Flag { fn default()->Self { Self{value:false} } }
#[derive(Default)]
pub struct Unit;
struct Pair(u8,u8);
fn many(a:bool,b:bool,c:bool,d:bool){}
fn few(a:bool,b:bool,c:bool){}
fn make(){
    let _ = Unit::default();
    let _ = Unit;
    let _ = Pair { 0:1, 1:2 };
    let _ = Pair(1,2);
    let _ = Data { other:2, _data:1 };
    let _ = Data { _data:1, other:2 };
}
#[non_exhaustive]
pub struct Open { pub value:u32 }
#[non_exhaustive]
pub enum Ext { One, Two }
struct HTTP;
struct Config { use_light:bool, use_fast:bool, use_all:bool }
enum Color { DarkGreen, DarkRed, DarkBlue }
struct Point { x:u32, y:u32, z:u32 }
fn point(x:u32,y:u32,z:u32) {
    let _ = Point { y,x,z };
    let _ = Point { x,y,z };
}
struct User { user_name:String, user_age:u8, user_id:u32 }
struct Sample { sample_code:u32, index:u32, count:u32 }
