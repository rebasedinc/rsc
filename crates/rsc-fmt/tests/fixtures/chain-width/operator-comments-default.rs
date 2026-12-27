fn build() {
    const N: u8 = // reserved
        value(1, 2);
    static CODE: i32 =
        /* initial state */
        calculate(true);
    if let Some(v) = // reason
        test()
    {
        next(v);
    }
    let value = left(1) + /* unchanged */ middle(2) + right(3);
    let sum = left(2)
        // keep
        + right(1);
    let result = left(1) + right(/* reason */ 2);
    consume(
        left(1)
            // keep
            + right(2),
    );
    match result {
        Some(v)
            if ok(v) // guard
                && ready(v) =>
        {
            true
        }
        _ => false,
    }
}
