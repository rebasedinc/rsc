fn f() {
    writer.fold(vec![
        (Point::new(0, 2)..Point::new(2, 2), FoldPlaceholder::test()),
        (Point::new(2, 4)..Point::new(4, 1), FoldPlaceholder::test()),
    ]);
    assert!(matches!(
        sock.remote_address_with_a_long_name(),
        Err(ErrorCode::InvalidStateOfTheSocket)
    ));
    let x = Config {
        fields: vec![Field {
            key: "new_field".to_string(),
            value: FieldValue::Static(OwnedValue::from("new_value")),
        }],
        targets: vec![Some(ColorTargetState {
            format: TextureFormat::Rgba8UnormSrgb,
            blend: None,
            write_mask: ColorWrites::ALL,
        })],
    };
    let y = vec![
        // An empty directory.
        (Point::new(0, 2), FoldPlaceholder::test()),
        (Point::new(2, 4), FoldPlaceholder::test()), // second
        (Point::new(2, 4), FoldPlaceholder::test()),
    ];
}
