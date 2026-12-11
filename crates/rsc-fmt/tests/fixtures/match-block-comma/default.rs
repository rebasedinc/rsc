fn evaluate(value: u8) {
    match value {
        0 => {}
        1 => {
            f();
            g();
        }
        2 => unsafe {
            f();
            g();
        },
        3 => Record { field: 3 },
        _ => take(value),
    }
}
fn pair(value: Option<u8>) {
    match value {
        Some(x) => (Some(x), true),
        None => (None, false),
    }
}
