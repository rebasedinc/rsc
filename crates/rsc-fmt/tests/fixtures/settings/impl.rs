impl T for S {
    fn b(&self) {}
    const Z: u8 = 1;
    m! {}
    type B = u8;
    // About A.
    #[a]
    type A = u8;
    fn a(&self) { impl S { fn c() {} const C: u8 = 1; } }

    const Y: u8 = 1;
}
trait T { fn a(); const B: u8; type C; }
