#![allow(unused)]
use std::collections::{HashMap,HashSet};
fn fill(m:&mut HashMap<u32,u32>,s:&mut HashSet<u32>,mut v:Vec<u32>,key:u32){
    if !m.contains_key(&key){m.insert(key,1);}
    if !s.contains(&key){s.insert(key);}
    v=v.into_iter().filter(|x|*x>0).collect();
    if v.last()==Some(&key){v.pop();}
    assert!(v.is_empty());
    assert!(v.len()==2);
    let mut spare=Vec::new();
    spare.push(key);
    let mut used=Vec::new();
    used.push(key);
    let _=used.len();
    let _=HashMap::<u32,()>::new();
    let _=HashMap::<u32,u32>::new();
}
unsafe fn parts(p:*mut u8,n:usize,c:usize){
    let _=unsafe{Vec::from_raw_parts(p,n,n)};
    let _=unsafe{Vec::from_raw_parts(p,n,c)};
}
fn tuple(a:[u8;3])->(u8,u8,u8){(a[0],a[1],a[2])}
fn pop(mut list:Vec<i32>){
    if list.last().is_some_and(|x| *x>2){list.pop().unwrap();}
}
