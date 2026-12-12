enum Variant {
    A {/* short */} = 0,
    B {
        // note
    } = 2,
    C(
        /*a
        b*/
    ) = 4,
    D {
        /* name */ #[attr]
        f: usize,
    } = 6,
    E(/* a longer comment before the field */ #[attr] usize) = 7,
}
