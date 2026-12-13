fn f() {
    match input {
        A => match value {
            Some(x) => x,
            None => 0,
        }, // note
    }
}
fn g() {
    match input {
        A => match value {
            Some(x) => x,
            None => 0,
        }, // note
           // continued
    }
}
