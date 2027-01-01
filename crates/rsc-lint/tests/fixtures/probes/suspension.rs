//! Each guard that crosses a suspension gets one finding. A different future or a later binding cannot keep it alive.
#![warn(clippy::await_holding_lock, clippy::await_holding_refcell_ref)]
#![allow(unused)]
use std::{cell::RefCell, sync::{Mutex, RwLock}};

async fn pause() {}
async fn later(m: &Mutex<u8>, r: &RwLock<u8>, c: &RefCell<u8>) {
    pause().await;
    let guard = m.lock().expect("lock");
    {
        let read = r.read().unwrap();
        pause().await;
        drop(read);
    }
    let cell = c.borrow_mut();
    pause().await;
    drop((guard, cell));
}

fn nested(m: &Mutex<u8>) {
    let future = async {
        let _held = m.lock().unwrap();
        pause().await;
    };
}
async fn scopes(m: &Mutex<u8>) {
    { let short = m.lock().unwrap(); }
    let done = m.lock().unwrap();
    drop(done);
    pause().await;
    let done = 2;
    let last = m.lock().unwrap();
    let inner = async { pause().await };
    drop((done, last));
}

struct Other;
impl Other { fn lock(&self) -> Option<u8> { Some(1) } }
async fn lookalike(m: &Other) {
    let value = m.lock().unwrap();
    pause().await;
    std::hint::black_box(value);
}

async fn borrowed(m: &Mutex<Vec<u8>>, r: &RwLock<u8>) {
    let mut value = m.lock().unwrap();
    value.push(1);
    let mut guard = r.write().unwrap();
    *guard = 1;
    std::hint::black_box(&guard);
    pause().await;
    drop((guard, value));
}

async fn moved(m: &Mutex<u8>) {
    let guard = m.lock().unwrap();
    std::hint::black_box(guard);
    pause().await;
}
