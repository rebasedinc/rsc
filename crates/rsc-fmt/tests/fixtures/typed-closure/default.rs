fn make() {
    let f0 = Func::wrap(&mut store, |_caller: Caller<()>| -> u32 { 0x1234 });
    let g = || -> u32 { value };
    let h = || -> u32 { call(value) };
    let i = || -> u32 {
        let n = compute();
        n
    };
    let j = || -> u32 { 42 };
    let k = || -> u32 {
        /* keep */
        42
    };
    let longer = || -> u32 {
        a_really_long_function_for_testing_with_a_real_input_and_a_result(first_value, second_value)
    };
}
