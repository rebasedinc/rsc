#![allow(unused, for_loops_over_fallibles)]
use std::collections::HashMap;
fn see(x:u8){}
fn flow(mut v: Vec<u8>, m: &HashMap<u8,u8>, a: &[u8], b:&mut [u8], mut n: usize, mut it: impl Iterator<Item=u8>, s:&str, flag: bool) {
    let mut index = 0;
    for x in a { see(*x); index += 1; }
    for x in v.iter() { see(*x); }
    for x in &v { see(*x); }
    for (k, _) in m { see(*k); }
    for (i,x) in s.chars().enumerate() { let _ = &s[i..]; }
    for (i,x) in s.char_indices() { let _ = &s[i..]; }
    for i in 0..a.len() { see(a[i]); }
    for i in 0..n { b[i] = a[i]; }
    for x in &mut *b { *x = 7; }
    for i in 0..n { n = 1; see(i as u8); }
    for _ in 0..n { v.push(2); }
    for x in [3] { see(x); }
    for x in it.next() { see(x); }
    for (_,x) in v.iter().enumerate() { see(*x); }
    for x in v.into_iter() { see(x); }
    while let Some(x)=it.next() { see(x); }
    while flag { see(1); }
}
fn once(a:&[u8]) { for x in a { see(*x); break; } }
fn repeat(a:&[u8]) { for x in a { see(*x); } }
fn wait() -> ! { loop {} }
fn forever() { loop { see(1); } }
fn spin(flag:&std::sync::atomic::AtomicBool) { while flag.load(std::sync::atomic::Ordering::Relaxed) {} }
fn search(a:&[u8]) -> Option<&u8> {
    for x in a { if *x==8 { return Some(x); } }
    None
}
fn flatten(a:Vec<Option<u8>>) { for x in a { if let Some(v)=x { see(v); } } }
fn pop(mut a:Vec<u8>) { while !a.is_empty() { let x=a.pop().unwrap(); see(x); } }
fn matches(mut a:Vec<u8>) {
    loop { match a.pop() { Some(x)=>see(x), None=>break } }
}
fn float(mut x:f64){while x != 1.0 {x+=0.1;}}
fn unbounded(){for i in 0.. { see(i as u8); }}
fn fill(mut xs:[u8;5]) {
    for i in 0..xs.len() { xs[i]=3; }
}
fn ready(){
    use std::sync::atomic::{AtomicBool,Ordering};
    let ready=AtomicBool::new(true);
    while ready.load(Ordering::Acquire) {}
    while ready.load(Ordering::Acquire) { std::hint::spin_loop(); }
}
