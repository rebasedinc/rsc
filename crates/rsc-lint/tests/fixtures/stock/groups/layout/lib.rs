#![allow(unused)]
const BUFFER:[u8;2048]=[0;2048];
const SMALL:[u8;8]=[0;8];
struct End{first:u32,tail:[u8;0]}
struct Data{first:u32,tail:[u8;1]}
enum Choice{Small(u8),Large([u8;512])}
#[repr(usize)]
enum NonPortable{Big=0x1_0000_0000,Small=2}
#[derive(Clone,Copy)]
struct Large([u8;512]);
fn boxed(x:Box<u32>)->u32{*x}
fn big(x:Large)->u8{x.0[0]}
fn small(x:&u8)->u8{*x}
fn returns(n:u32)->Box<u32>{Box::new(n)}
fn stack(){
    let data=[0u8;16384];
    std::hint::black_box(data);
    let _=Box::pin(42u8);
}
unsafe fn copy(p:*const u32,q:*mut u32,n:usize){
    unsafe {std::ptr::copy_nonoverlapping(p,q,n*std::mem::size_of::<u32>());}
    unsafe {std::ptr::copy_nonoverlapping(p,q,n);}
}
union Raw{a:u32,b:i32}
#[repr(C)]
union Specified{a:u32,b:i32}
async fn pinned(){
    let mut future=Box::pin(async{42});
    let _=future.as_mut().await;
}
