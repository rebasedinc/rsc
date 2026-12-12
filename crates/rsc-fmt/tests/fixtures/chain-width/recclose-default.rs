fn f() {
    call(
        x,
        (1, 2, 3, |x| {
            foo();
            bar(x)
        }),
    );
    call(x, (1, 2, |x| foo(x)));
    call(x, (1, 2, |x| foo(x)));
    call(x, (1, 2, 3, |x| foo(x)));
    call(
        x,
        (1, x.into(), |x| {
            foo();
            bar()
        }),
    );
}
