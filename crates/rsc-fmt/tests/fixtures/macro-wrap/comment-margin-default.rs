fn f() {
    let entries = vec![
        // First entry.
        directory([("a", file("hello"))]), // The next directory contains the files in the order in which the test reads them.
        directory([("b", file("world")), ("a", file("hello")), ("c", file("!"))]), // The third directory is empty.
        directory([]),
    ];
}
