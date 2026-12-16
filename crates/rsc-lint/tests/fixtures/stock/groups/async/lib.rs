#![allow(unused)]
#![feature(rustc_private)]
extern crate parking_lot;
use std::sync::{Mutex,Arc};
use std::cell::RefCell;
use std::rc::Rc;
struct Handle(Rc<u8>);
unsafe impl Send for Handle{}
async fn pause(){}
async fn task(m:&Mutex<u8>,c:&RefCell<u8>){
    let lock=m.lock().unwrap();
    let cell=c.borrow();
    let name=String::new();
    pause().await;
    drop((lock,cell,name));
}
async fn idle()->u8{1}
async fn nested()->impl std::future::Future<Output=()>{async{}}
fn manual()->impl std::future::Future<Output=u8>{async {1}}
fn transfer()->impl std::future::Future<Output=u8>{
    async { let value=Rc::new(3); pause().await; *value }
}
fn checks(m:&Mutex<Option<u8>>){
    let _=Arc::new(RefCell::new(2));
    let _=Arc::new(2);
    let _=pause();
    let lock=parking_lot::Mutex::new(3); let _=lock.lock();
    if let Some(_)=*m.lock().unwrap(){let _again=m.lock();}
}
async fn big(){let data=[0u8;2048]; pause().await;std::hint::black_box(data);}
async fn caller(){big().await; pause().await;}
fn blocks(){let _job=async {pause().await};}
trait Run {async fn run(&self);}
struct Empty;
impl Run for Empty{async fn run(&self){println!("run");}}
struct Noop;
impl std::task::Wake for Noop{fn wake(self:Arc<Self>){}}
fn duration(m:&Mutex<Vec<u8>>){let guard=m.lock().unwrap(); let n=guard.len(); println!("{n}");}
fn work(){
    let future=async {1};
    let _value=async {future.await};
    let _nested=async {async {3}};
    let mutex=Mutex::new(1);
    if let Err(cause)=mutex.lock(){drop(cause);}else{let _guard=mutex.lock();};
}
trait Has {async fn compute()->u32;}
struct Busy;
impl Has for Busy{async fn compute()->u32{1}}
