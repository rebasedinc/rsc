//! An `async` block around one future.
#![warn(clippy::redundant_async_block, clippy::async_yields_async, clippy::let_underscore_future)]
#![allow(unused)]
use std::future::{Future, IntoFuture};
use std::pin::Pin;

struct Ready;
impl Future for Ready {
    type Output = u8;
    fn poll(self: Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<u8> {
        std::task::Poll::Ready(1)
    }
}
struct Later;
impl IntoFuture for Later {
    type Output = u8;
    type IntoFuture = Ready;
    fn into_future(self) -> Ready {
        Ready
    }
}
async fn one() -> u8 {
    1
}
fn two() -> impl Future<Output = u8> {
    Ready
}
fn three() -> Pin<Box<dyn Future<Output = u8>>> {
    Box::pin(one())
}
fn four() -> u8 {
    4
}
struct Holds<F> {
    f: F,
    r: Ready,
}

async fn blocks(f: impl Future<Output = u8>, g: impl Future<Output = u8> + Copy, r: Ready, l: Later) {
    let a = async { f.await };
    let a = async { g.await };
    let a = async move { g.await };
    let a = async { r.await };
    let a = async { l.await };
    let a = async { one().await };
    let a = async { two().await };
    let a = async { three().await };
    let a = async { async { 1 }.await };
    let a = async { (async { 1 }).await };
    let a = (async { async { 1 }.await });
    let a = async { { async { 1 }.await } };
}

async fn discarded(f: impl Future<Output = u8>) {
    let a = async { f.await; };
    let b = async { async { 1 }; };
    let c = async { async { 1 }.await; };
    let d = async { return async { 1 }.await; };
}

async fn captures(x: String, y: u8) {
    let a = async { async { x.len() }.await };
    let a = async { async move { y }.await };
    let a = async move { async move { y }.await };
    let a = async move { async { y }.await };
    let z = 3;
    let a = async { async { let z = 4; z }.await };
}

fn fields(h: Holds<Ready>, i: Holds<u8>) {
    let a = async { h.r.await };
    let b = async { i.r.await };
}

fn generic<F: Future<Output = u8>>(f: F) -> impl Future<Output = u8> {
    async { f.await }
}
fn generic_copy<F: Future<Output = u8> + Copy>(f: F) -> impl Future<Output = u8> {
    async move { f.await }
}
fn generic_into<F: IntoFuture<Output = u8>>(f: F) -> impl Future<Output = u8> {
    async { f.await }
}
fn generic_where<F>(f: F) -> impl Future<Output = u8>
where
    F: Future<Output = u8>,
{
    async { f.await }
}
fn boxed(f: Pin<Box<dyn Future<Output = u8>>>) -> impl Future<Output = u8> {
    async { f.await }
}
fn local() {
    let f = async { 1 };
    let a = async { f.await };
    let f = one();
    let a = async { f.await };
    let f = two();
    let a = async { f.await };
    let mut f = std::pin::pin!(async { 1 });
    let a = async { f.await };
}
fn attribute(f: Ready) {
    let a = async {
        // a comment
        f.await
    };
}

fn yields(r: Ready) {
    let a = async { one() };
    let a = async { two() };
    let a = async { three() };
    let a = async { four() };
    let a = async { async { 1 } };
    let a = async { r };
    let a = async { Ready };
    let a = async { Later };
    let a = async { let b = async { 1 }; b };
    let a = async { let b = one(); b };
    let a = async { { one() } };
    let a = async { if four() == 4 { one() } else { one() } };
    let a = async { return one() };
    let a = async { return one(); };
    let a = async || one();
    let a = async || Ready;
    let a = async || { one() };
    let a = async |x: Ready| x;
    let a = async || async { 1 };
    let a = async { (one()) };
}

fn discards(r: Ready) {
    let _ = one();
    let _ = two();
    let _ = three();
    let _ = four();
    let _ = r;
    let _ = async { 1 };
    let _ = Later;
    let _: Ready = Ready;
    let _ = Ready;
}

macro_rules! block {
    ($e:expr) => {
        async { $e.await }
    };
}
fn macros(r: Ready) {
    let a = block!(r);
}

struct S(u8);
impl S {
    async fn method(&self) -> u8 {
        1
    }
    fn body(&self) {
        let a = async { self.method().await };
        let a = async { self.method() };
        let a = async { Self::method(self) };
        let a = async { Self::method(self).await };
    }
}
