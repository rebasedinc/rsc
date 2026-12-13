fn check() {
    fn_call()
        // map result
        .map(foo);
    let value = session? // request
        // run the next action
        .run()?
        .next()?;
    x.y()
        // last method
        .z();
    a.b.c
        // last field
        .d;
    let a = abc /* receiver */
        .bar()
        .baz();
    let b = track(
        session
            // action
            .go(),
    );
    let c = if cond { one } else { two }
        // first method
        .run();
    outer(
        x? /* ? */
            .go(),
    );
}
#[test]
fn setup() {
    let config = builder()
        // configure
        .name(name)
        .id();
}
