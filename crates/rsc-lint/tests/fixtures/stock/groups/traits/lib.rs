#![allow(unused)]
use std::fmt::{self,Display};
#[derive(PartialEq,Eq,PartialOrd)]
struct Rank(u8);
impl Ord for Rank { fn cmp(&self,other:&Self)->std::cmp::Ordering{self.0.cmp(&other.0)} }
#[derive(PartialEq)]
pub struct Local(u8);
#[derive(Hash)]
struct Id(u8);
impl PartialEq for Id{fn eq(&self,b:&Self)->bool{self.0==b.0} fn ne(&self,b:&Self)->bool{!self.eq(b)}}
#[derive(Copy)]
struct Number(u8);
impl Clone for Number { fn clone(&self)->Self{Self(self.0)} }
#[derive(Clone,Copy,Eq,PartialEq,Ord)]
struct Size(u8);
impl PartialOrd for Size {fn partial_cmp(&self,b:&Self)->Option<std::cmp::Ordering>{self.0.partial_cmp(&b.0)}}
trait Label{fn label(&self)->u8{0} fn id(&self)->u8;}
impl Label for Number{ fn id(&self)->u8{self.0} }
pub struct Error;
impl fmt::Debug for Error{fn fmt(&self,f:&mut fmt::Formatter)->fmt::Result{f.write_str("error")}}
impl Display for Error{fn fmt(&self,f:&mut fmt::Formatter)->fmt::Result{f.write_str("error")}}
impl std::error::Error for Error{}
impl From<i16> for Number{fn from(v:i16)->Self{Self(u8::try_from(v).unwrap())}}
impl Into<u8> for Number{fn into(self)->u8{self.0}}
impl TryFrom<u8> for Number{type Error=std::convert::Infallible; fn try_from(n:u8)->Result<Self,Self::Error>{Ok(Self(n))}}
impl TryFrom<&str> for Local{type Error=(); fn try_from(s:&str)->Result<Self,Self::Error>{Ok(Self(0))}}
impl Number{fn to_string(&self)->String{self.0.to_string()}}
impl Error{fn to_string(&self)->String{"error".into()}}
impl ToString for Local{fn to_string(&self)->String{self.0.to_string()}}
fn init(){let _:String=Default::default(); let _=String::default();}
