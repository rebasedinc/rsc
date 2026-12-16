#![allow(unused,unconditional_panic)]
use std::ops::Deref;
fn accepts(_: &u32) {}
fn spans(a:&[u8],s:&str,n:usize,p:*const u8,q:*const u8,mut x:u32, r:&u32,t:&Box<u32>){
    let _ = 0..=n-1;
    let _ = 0..n+1;
    let _ = 0..n+2;
    let _ = 8..3;
    let _ = 3..8;
    let _ = a[n];
    let _ = &a[1..n];
    let _ = [1,2,3][8];
    let _ = [1,2,3][2];
    let _ = &s[1..n];
    let _ = *&x;
    let _ = &a[..];
    let _ = &a[1..];
    let _ = &s[..];
    let _ = a.len() * std::mem::size_of::<u8>();
    let _ = &[b'a', b'b'];
    let _ = &[b'a', 2];
    let _ = p == std::ptr::null();
    let _ = p as usize == q as usize;
    let _ = p == q;
    accepts(&mut x);
    accepts(&x);
    accepts(&r);
    let _ = &*r;
    let _ = t.deref();
}
fn ranges(n:usize,v:Vec<u8>){
    let _ = &v[..];
    for i in 0..=n-1 { accepts(&0); }
    for i in 0..n+1 { accepts(&0); }
}
