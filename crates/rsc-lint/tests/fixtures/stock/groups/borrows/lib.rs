#![allow(unused,const_item_interior_mutations)]
use std::cell::Cell;
use std::any::Any;
const FLAG:Cell<u8>=Cell::new(1);
fn data(mut name:String,other:&String,n:u32){
    name=other.clone();
    let _=FLAG.get();
    let _=vec![std::rc::Rc::new(2);4];
    let _=vec![2;4];
    let copy=name.clone();
    drop(copy);
    let x:Box<dyn Any>=Box::new(0);
    let _: &dyn Any=&x;
    call(&[other.clone()]);
    generic(&n);
    let ref r=n;
}
fn call(xs:&[String]){}
fn generic(v:impl std::fmt::Debug){}
fn length(s:String)->usize{s.len()}
fn view(s:&mut String)->usize{s.len()}
fn change(s:&mut String){s.clear();}
fn first(xs:&[u8])->u8{xs[0]+xs[1]+xs[2]+xs[3]}
fn arrays(a:&[u8]){if let [_,_,..]=a{let _=a[0];}}
fn keys(m:&std::collections::HashMap<std::cell::Cell<u8>,u8>) {}
fn head(value:Option<&[u32]>){if let Some(slice)=value{println!("{}",slice[0]);}}
