struct A {
    a:         u8,
    long_name: u8,
    // A comment
    b:         u8,

    c: u8,
    a_name_with_more_than_twenty_letters: u8,
    d: u8,
    pub e: u8,
    #[a]
    pub(crate) f: u8,
}
struct B(u8, u16);
fn f() {
    let a = A {
        a:         1,
        long_name: 2,
    };
    let a = A {
        a:         1,
        long_name: 2,

        b: 3,
        a_name_with_more_than_twenty_letters: a_function_with_a_long_name(an_argument),
    };
    let a = A {
        a: a_function_with_a_long_name(an_argument),
        long_name: another_function(an_argument),
        ..b
    };
    let a = A {
        a: a_function_with_a_long_name(an_argument),
        long_name: another_function(an_argument),
        b,
    };
}
enum C {
    D { a: u8, long_name: u16 },
}
