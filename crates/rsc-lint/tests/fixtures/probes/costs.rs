//! An array occupies space in the stack frame or the awaited future. A boxed element changes a collection's layout.
#![warn(clippy::large_futures, clippy::large_unopt_stack_frames, clippy::vec_box, clippy::mutex_atomic, clippy::mutex_integer)]
#![warn(clippy::unit_return_expecting_ord, clippy::diverging_sub_expression, clippy::recursive_format_impl)]
use std::sync::Mutex;
pub async fn hold(_: [u8; 32768]) {}
pub async fn wait() { hold([0; 32768]).await; }
pub fn large() {
    let bytes = [0u8; 1_000_000];
    std::hint::black_box(&bytes);
}
struct Small { items: Vec<Box<u8>> }
pub fn locks() {
    let _flag = Mutex::new(true);
    let _count = Mutex::new(1u32);
}
pub fn sort(v: &mut [i32]) { v.sort_by_key(|x| { x.abs(); }); }
pub fn stop() -> ! { loop {} }
pub fn never() { let _ = Some(stop()); }
pub struct Text;
impl std::fmt::Display for Text {
    fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let _ = self.to_string();
        Ok(())
    }
}
