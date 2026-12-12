fn foo() {
    let f = |#[allow(C)] a: u32,
             #[cfg(something)] b: i32,
             #[cfg_attr(something, cfg(nothing))]
             #[deny(C)]
             c: i32| {};
}
