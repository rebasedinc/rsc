#![allow(unused)]
fn take(n:u32){}
fn cond(v:Option<u32>,r:Result<u32,u8>){
    assert!(r.is_ok());
    if let Some(x)=r.ok(){take(x);}
    if let Ok(x)=r {take(x);}
    let _=v.as_ref().map_or(&[][..],std::slice::from_ref);
    v.map(|x|take(x));
    r.map(|x|take(x));
    let _=Some(2).map(|x|x+1);
    r.ok();
    if v.is_some(){take(v.unwrap());}
    if v.is_none(){take(v.unwrap());}
}
fn choose(v:Option<u32>)->u32{if let Some(x)=v{x+1}else{0}}
fn early(v:Option<u32>)->Option<u32>{if v.is_none(){return None;} v}
fn value(v:Option<u32>)->Option<u32>{Some(v?)}
fn tail(v:Option<u32>)->Option<u32>{return Some(v?);}
fn add(v:Option<u32>)->Option<u32>{let x=v?; Some(x+1)}
fn res(v:Option<u32>)->Result<u32,u8>{if v.is_none(){panic!("missing");} Ok(v.unwrap())}
fn wrap(n:u32)->Result<u32,u8>{Ok(n+2)}
fn double(v:Option<u32>)->Option<u32>{v.map(|x|x*2)}
fn single(n:u32)->u32{n+1}
fn extra(x:u32){let _=Some(x).map(single);}
fn fallible()->Result<(),()>{return Err(())?;}
fn parse(text:String)->Result<u8,()> {let n=text.parse::<u8>().unwrap(); if n>3{Ok(n)}else{Err(())}}
#[allow(clippy::question_mark_used)]
fn guard(n:Option<u32>)->Option<u32>{if n.is_none(){return None;} n}
fn stop(flag:bool)->Result<(),()>{if flag{return Err(())?;} Ok(())}
