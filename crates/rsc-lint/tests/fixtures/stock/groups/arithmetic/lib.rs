#![allow(unused,deprecated)]
use std::num::NonZeroU32;
fn calc(a:u32,b:u32,small:u8,v:f32,f:f64,nz:NonZeroU32){
    let _=a<=u8::MAX as u32;
    let _=a<=10;
    let _=42;
    let _=42u32;
    let _=if a>b{b-a}else{0};
    let _=if a>b{a-b}else{0};
    let _=std::u32::MAX;
    let _=u32::MAX;
    if b!=0 {let _=a/b;}
    let _=u32::BITS-1-a.leading_zeros();
    let _=u32::BITS-small.leading_zeros();
    let _=u8::BITS-small.leading_zeros();
    let _=u64::from(a)/u64::from(nz.get());
    let _=nz.get().leading_zeros();
    let _=!(f<0.0);
    let _=!(a<b);
    let _=a+b<a;
    let _=1.0000000000000001f32;
    let _:f32=16_777_217.0;
    let _=v.exp()-1.0;
    let _=v*v+v;
    let _=f.ln()/2.0f64.ln();
}
fn log(x:u32)->u32{31-x.leading_zeros()}
