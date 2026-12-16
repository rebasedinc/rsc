#![allow(unused)]
fn check(range:std::ops::Range<u8>, v:Option<u32>){
    let _=range.start;
    let _=range.end;
    println!("test");
    eprintln!("test");
    let _:u8=(1..4).sum();
    let _=(1..4).count();
    let _=std::collections::HashMap::<u8,u8>::new();
    let _=std::collections::BTreeMap::<u8,u8>::new();
    let _=v.is_some_and(|i|i>1);
    let _=v.is_some();
}
fn decide(x:i32)->i32{if x<0{-1}else if x==0 {0}else{1}}
fn flat(x:i32)->i32{x}
