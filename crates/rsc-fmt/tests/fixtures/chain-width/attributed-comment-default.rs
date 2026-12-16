fn get() {
    #[allow(unused)]
    // read the current value
    unsafe {
        get(value)
    }
}
fn other() {
    // read the current value
    unsafe { get(value) }
}
