#![allow(unused,deprecated,invalid_value,dropping_copy_types,forgetting_copy_types)]
use std::mem;
struct Plain(u32);
fn sequence(mut a: Option<u32>,mut s: String,mut x:Box<u32>,v:u32,n:usize) {
    let _ = mem::replace(&mut a,None);
    let _ = mem::replace(&mut a,Some(v));
    let _ = mem::replace(&mut s,String::new());
    let _ = mem::replace(&mut s,String::from("a"));
    let _ = unsafe { mem::replace(&mut s,mem::uninitialized()) };
    drop(Plain(v));
    drop(String::new());
    mem::forget(Plain(v));
    mem::forget(String::new());
    let _ = Box::new(String::new());
    let _ = Box::new(v);
    x = Box::new(2);
    let mut a=Vec::new();
    a.push(1);
    a.push(2);
    let _ = Vec::<u8>::with_capacity(0);
    let _ = Vec::<u8>::with_capacity(1);
    let mut b=Vec::<u8>::new();
    b.reserve(n);
    let mut c=Vec::<u8>::with_capacity(n);
    c.resize(n,0);
    let _ = vec![Vec::<u8>::with_capacity(5);4];
    let _ = vec![Vec::<u8>::new();4];
    let _ = vec![0..n];
    let _ = vec![0..n,1..n];
    let _ = &vec![1,2,3];
    let _ = u32::from(v);
    let _ = u64::from(v);
    let _ = vec![get();0];
    let _ = vec![get();1];
}
fn get()->u8{4}
fn slice(_: &[u8]) {}
fn allocations() {
    let x:Box<String>=Box::new(String::new());
    slice(&vec![1,2,3]);
    slice(&[1,2,3]);
}
