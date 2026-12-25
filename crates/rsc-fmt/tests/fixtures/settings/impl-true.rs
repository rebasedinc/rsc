impl T for S {
    // About A.
    #[a]
    type A = u8;
    type B = u8;

    const Y: u8 = 1;
    const Z: u8 = 1;

    m! {}

    fn b(&self) {}

    fn a(&self) {
        impl S {
            const C: u8 = 1;

            fn c() {}
        }
    }
}
trait T {
    fn a();
    const B: u8;
    type C;
}
