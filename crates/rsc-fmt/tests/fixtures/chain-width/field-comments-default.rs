struct B {
    longer: u8, // first
    tiny: u16,  // second

    even_longer_than_the_first: u8, // third
    y: i32,                         // last
}
fn expr() {
    let a = A {
        x: 1,               // first
        longer: call(x, y), // second
        z: 32,              // last
    };
}
fn call() {
    call(
        x,            // first
        longer(x, y), // second
        z,            // last
    );
}
struct S {
    a: u8, // LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL
    longer_field_name: u16, // second
    b: u8, // next
}
struct Example {
    first_configuration_value: Vec<u16>, // local configuration values
    second_configuration_value: Vec<u16>, // selected configuration values
    next: Vec<u16>,                      // next values
}
