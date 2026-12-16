#![allow(unused,redundant_semicolons)]
struct Data{v:u8}
fn take(x:&str){}
fn foo(x:u32){}
fn go(mut a:u32,mut b:u32,v:Option<u32>,s:&&str){
    a=b; b=a;
    let tmp=a; a=b; b=tmp;
    Data{v:0}.v=3;
    let n:u32=3u32;
    let _=v.map(|x|u64::from(x));
    let _=v.map(|x|x.count_ones());
    let _=v.map(|x|x+2);
    let _=(|x:u32| x+1)(a);
    foo(a);;
    for i in 0..4 { if i==2 {continue;} }
    let _=(0)..(a);
    take(*s);
    take(s);
}
fn end(){foo(2)}
fn inside(){ { foo(1) }; }
fn outside(){ { foo(2); } }
fn spare(){ ; }
fn finished(){
    foo(2)
}
fn statements(v:bool){
    { foo(1); }
    if v {foo(2);};
    foo(3);
}
