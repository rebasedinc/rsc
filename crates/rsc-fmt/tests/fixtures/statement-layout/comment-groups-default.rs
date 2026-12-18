struct WithAttr {
    #[cfg(unix)]
    first_longer: usize, // label
    #[cfg(unix)]
    next: usize, // note
    #[cfg(unix)]
    last: usize,
}
struct WithLeading {
    /// description
    first_longer: usize, // label
    next: usize, // note
    last: usize,
}
#[derive(Debug)]
struct Owner {
    width: f32,  // relative
    height: f32, // relative
}
enum Mixed {
    Aaaaaaaa, // a
    #[cfg(unix)]
    B, // b
    Ccccccccccccccc, // c
    D,               // d
}
fn f() {
    let ops = [
        Op::new(first_argument_value)
            .with(second_argument_value)
            .with(third_argument_value), // long
        Op::new(a), // short
        Foo {
            first: first_argument_value,
            second: second_argument_value,
            third: third_value,
        }, // record
        Op::new(b), // after
    ];
    let regs = Set::empty()
        .with(gpr(14))
        .with(gpr(15))
        .with(vr_preg(13))
        .with(vr_preg(14))
        .with(vr_preg(15)); // unused
    match kind {
        Kind::First => first_call_with_a_longer_name(argument_value_one, argument_value_two), // named
        Kind::Second => 2, // second
        _ => 0,
    }
}
