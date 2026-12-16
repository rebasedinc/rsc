#![allow(unused)]
struct Data{key:u32,other:u32}
fn take(n:u32){}
fn result()->Option<u32>{Some(3)}
fn flag()->bool{true}
fn cases(v:Option<u32>,d:Data,x:u32,unit:()){
    if let Some(a)={ result() }{take(a);}
    if { flag() }{take(1);}
    if x>1 {take(1);take(2);}else{take(1);take(3);}
    if let 3=x {take(3);}
    if x==3 {take(3);}
    let _=unit;
    let value=match v {Some(n)=>n,None=>return};
    match x{1|2|3=>take(1),_=>take(0)}
    match &v {Some(n)=>take(*n),None=>()}
    let ref r=x;
    let &ref s=&x;
    let a=&x;
    if flag(){take(1);}else if flag(){take(2);}
    let y=if x>1{x}else{return};
    let Data{key,other,..}=d;
    let Data{key,..}=d;
    let Data{key,other}=d;
}
fn exit(x:u8){if x>3{return;}else{take(1);}}
fn unit(_:()){}
fn reference(&ref n:&u32){take(*n);}
fn increment(value:i32)->i32{value+1}
fn init()->i32{
    let mut val=42;
    if flag(){val=increment(val);}
    val
}
fn refs(input:&String){
    match Some(input){Some(ref v)=>show(*v),None=>return}
}
fn show(_: &str){}
fn setup(flag:bool)->u8{let mut chosen=3; if flag{chosen=4;} chosen}
fn typed<'a>(&ref value:&&'a String)->&'a String{let _:&&String=value; *value}
