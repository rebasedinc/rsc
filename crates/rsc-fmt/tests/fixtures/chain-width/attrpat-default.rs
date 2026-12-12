fn f() {
    let Foo {
        #[cfg(all())]
        a,
        #[cfg(all())]
            b: x,
    } = foo;
}
