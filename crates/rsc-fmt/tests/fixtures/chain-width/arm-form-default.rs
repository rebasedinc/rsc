fn f() {
    match input {
        A => match value {
            Some(x) => x,
            None => 0,
        },
        B => {
            if cond {
                true
            } else {
                false
            }
        }
        _ => 0,
    }
}
