fn get() {
    let p = raw::get();
    unsafe { closure(if p.is_null() { None } else { Some(&*p) }) }
}
fn long() {
    unsafe {
        closure(if p.is_null() {
            None
        } else {
            Some(value_without_a_short_representation(p))
        })
    }
}
