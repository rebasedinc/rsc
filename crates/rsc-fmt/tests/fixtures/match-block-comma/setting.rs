fn f(x: u8) -> u8 {
    match x {
        0 => {},
        1 => {
            one();
            two()
        },
        2 => unsafe { three() },
        3 => {
            four_with_a_long_name(first_argument_with_a_name)
                + five_with_a_long_name(second_argument_with_a_name, 3)
        },
        4 => 'a: {
            break 'a;
        },
        // six
        5 => {
            six();
        }, // seven
        _ if y => match z {
            _ => {
                eight();
            },
        },
        _ => {
            nine();
        },
    }
}
#[observe]
fn g(x: u8) {
    match x {
        0 => {
            one();
        },
        1 => {
            two();
        },
        _ => {},
    }
}
