#![cfg_attr(windows, windows_subsystem = "windows")]
fn sibling(x: u8) {}
#[track_caller]
fn caller(a: u8) {
    if a == 0 {
        return;
    }
}
#[cfg_attr(all(), track_caller)]
fn caller2(a: u8) {}
#[macro_export]
macro_rules! example {
    () => {
        call(1)
    };
}
