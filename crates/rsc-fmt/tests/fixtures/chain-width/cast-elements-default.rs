fn f() {
    let cols = [Arc::new(create_string_array_with_len::<i32>(4096, 0.5, 100)) as ArrayRef];
    let col = (Arc::new(create_string_array_with_len::<i32>(4096, 0.5, 100)) as ArrayRef,);
    let plain = [Arc::new(create_string_array_with_len::<i32>(
        4096, 0.5, 100,
    ))];
}
