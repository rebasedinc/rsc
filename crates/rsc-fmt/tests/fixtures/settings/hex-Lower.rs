#[repr(align(0xab))]
struct A;
fn f() {
    match x {
        0xabc_defu32 | 0x1f..=0x2f => a(0xe0, "0xAb", 1E3, 0b1),
        _ => assert_eq!(0xab, b),
    }
    other!(0xAb; c);
}
macro_rules! m {
    () => {
        0xab
    };
}
