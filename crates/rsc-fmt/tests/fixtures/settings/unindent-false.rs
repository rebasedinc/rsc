fn f() {
    match a {
    #![b]
    // A comment
    1 => c,
    // A comment
    #[d]
    2 => {
        e();
        f()
    }
    3 => match g {
    _ => h,
    },
    _ => a_function_with_a_long_name(
        an_argument_name,
        another_argument_name,
        a_third_argument_name,
        b,
    ),
    }
}
