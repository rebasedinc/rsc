fn f() {
    let names = json!([
        "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "a10"
    ]);
    let names = json([
        "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "a10",
    ]);
    consume(json!([
        "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "a10"
    ]));
    let valid = assert!(matches!(
        sock.remote_address(),
        Err(ErrorCode::InvalidState)
    ));
    notify(assert!(matches!(
        sock.remote_address(),
        Err(ErrorCode::InvalidState)
    )));
    let items = vec![ConnectionAssignment {
        replica,
        shard: owner,
        next: Some(22),
    }];
    let point = wrap!(Point {
        x: first_with_a_long_name,
        y: other_value
    });
    let small = vec![Point { x: 0, y: 1 }];
    let test = || Ok(ensure!(if let ref mut _x @ 0 = 0 { 0 } else { 1 } == 1));
    let test = || Ok(ensure!(if let P::<u8> {} = p { 0 } else { 1 } == 1));
    event_stream.update_fields(acp::ToolCallUpdateFields::new().content(vec![
        acp::ToolCallContent::Content(acp::Content::new(error.clone())),
    ]));
    let formatted = vec![Arc::new(create_string_array_with_len::<i32>(4096, 0.5, 100)) as ArrayRef];
}
