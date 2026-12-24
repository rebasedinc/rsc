#[repr(align(0xAb))]
struct A;
fn f() { match x { 0xAbC_dEfu32 | 0x1F..=0x2f => a(0xE0, "0xAb", 1E3, 0b1), _ => assert_eq!(0xAb, b) } other!(0xAb; c); }
macro_rules! m { () => { 0xAb } }
