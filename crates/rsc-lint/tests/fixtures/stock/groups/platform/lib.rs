#![allow(unused,invalid_reference_casting,unsafe_op_in_unsafe_fn)]
#![feature(rustc_private)]
extern crate libc;
use std::arch::asm;
unsafe fn syntax(p:*const u8){
    unsafe { asm!(""); }
    unsafe { asm!("",options(att_syntax)); }
    unsafe { asm!("/* {} */",in(reg) p,options(nomem)); }
}
unsafe fn reads(p:*const u8,q:*const u8)->u8 {
    unsafe { p.read() + q.read() }
}
fn safe_block(p:*const u8){
    unsafe { p.read(); }
    // SAFETY: The caller supplies a readable pointer.
    unsafe { p.read(); }
    // SAFETY: This call only returns a number.
    let _ = 1;
}
#[macro_export]
macro_rules! call { ($v:expr)=>{unsafe { $v }} }
#[unsafe(no_mangle)]
pub fn exposed(){}
#[unsafe(no_mangle)]
pub extern "C" fn exported(){}
unsafe fn raw(p:*const std::ffi::c_void){
    let _=Box::from_raw(p as *mut std::ffi::c_void);
}
unsafe fn stuff(p:*mut u8,q:*mut u8,b:Box<u8>,n:usize){
    let _=std::ptr::NonNull::new_unchecked(Box::into_raw(b));
    let _=std::ptr::NonNull::new_unchecked(p);
    std::mem::swap(&mut *p,&mut *q);
    let mut values=Vec::<u8>::with_capacity(n);
    values.set_len(n);
}
unsafe fn change(x:&u8)->&mut u8 { &mut *(x as *const u8 as *mut u8) }
fn impossible(_: &std::convert::Infallible){}
unsafe fn read_pair(p:*const (u8,u8)){let _=std::ptr::read_volatile(p);}
fn len(s:&std::ffi::CStr)->usize{unsafe{libc::strlen(s.as_ptr())}}
fn invoke(){ let _=call!(1); }
fn reference()->&'static std::convert::Infallible { panic!() }
