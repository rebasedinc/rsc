//! A method chain of an option or a result. A closure with a statement keeps its value.
#![warn(clippy::expect_fun_call, clippy::manual_inspect, clippy::manual_is_variant_and, clippy::map_err_ignore)]
#![warn(clippy::map_flatten, clippy::map_unwrap_or, clippy::or_fun_call, clippy::return_and_then)]
#![allow(unused)]
fn load() -> u32 { 8 }
fn note(x: u32) {}

fn variants(a: Option<u32>, r: Result<u32, u8>, flag: bool) {
    let _ = a.and_then(|x| x.checked_add(1));
    let _ = a.map(|x| x.checked_add(1)).flatten();
    let _ = a.map(|x| x + 1).unwrap_or(3);
    let _ = a.map(|x| x > 1).unwrap_or(false);
    let _ = r.map_err(|_| "bad");
    let _ = r.map_err(|err| u32::from(err));
    let _ = a.unwrap_or(load());
    let _ = a.unwrap_or(8);
    let _ = a.expect(&format!("missing {flag}"));
    let _ = a.expect("missing");
    let _ = a.map(|x| { note(x); x });
    let _ = a.map(|x| { note(x); x + 1 });
}
fn more(a: Option<u32>) {
    let _ = a.map(|x| x > 7) == Some(true);
    let _ = a.map(|x| x > 7).unwrap_or_default();
}
fn finish(a: Option<u32>) -> Option<u32> {
    a.and_then(|x| x.checked_add(2))
}
