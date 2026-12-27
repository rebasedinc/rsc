fn f() {
    let a = b .. c;
    let a = b ..= c;
    let a = .. c;
    let a = ..= c;
    let a = b ..;
    let a = ..;
    let a = 1. .. 2.;
    let a = &d[1 ..][.. 2];
    let a = (0 .. e.len()).map(f);
    for g in 0 .. 10 {}
    match h {
        1 ..= 2 => 3,
        4 .. => 5,
        ..= 6 => 7,
        i @ 8 ..= 9 => 10,
        _ => 11,
    }
}
