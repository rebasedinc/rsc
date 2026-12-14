fn slice() {
    let args = parse_input(
        &b"one
two"[..],
    )
    .unwrap();
    let args = parse_input(&b"one two"[..]).unwrap();
    let args = run(&b"one
two"[..])
    .unwrap();
}
