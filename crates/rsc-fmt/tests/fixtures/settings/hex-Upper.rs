#[repr(align(0xAB))]
struct A;
fn f() {
    match x {
        0xABC_DEFu32 | 0x1F..=0x2F => a(0xE0, "0xAb", 1E3, 0b1),
        _ => assert_eq!(0xAB, b),
    }
    other!(0xAb; c);
}
macro_rules! m {
    () => {
        0xAB
    };
}
