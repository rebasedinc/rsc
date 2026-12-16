#![allow(unused)]
//! Public items.
#[derive(Default,Copy,Clone)]
struct Record{size:u32, other:u32}
impl Record{
    fn record()->Self{Self::default()}
    fn number(&self)->u32{3}
    fn size(&self)->u32{self.size}
}
impl std::fmt::Debug for Record {
    fn fmt(&self, f:&mut std::fmt::Formatter)->std::fmt::Result{ f.debug_struct("Record").field("size",&self.size).finish() }
}
pub struct Config{pub active:bool,private:()}
pub struct Public;
impl Public{pub fn reset(&self)->Self{Self}}
fn _private()->u8{1}
fn build(){
    let mut sample=Record::default();
    sample.size=9;
    let _=Record{size:1,other:2,..sample};
    let _=Record{..sample};
    let _=Record{size:1,other:2};
    let _=_private();
    let Public {}=Public;
}
#[inline]
pub fn good(){}
pub fn exposed(){}
trait Build{fn size(&self)->u32;}
impl Build for Record{fn size(&self)->u32{self.size}}
fn variant(v:Option<u8>){ match v {None{}=>(),Some(_)=>()} }
