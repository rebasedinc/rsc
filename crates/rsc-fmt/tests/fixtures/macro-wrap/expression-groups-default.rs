fn f() {
    let _ = writeln!(
        &mut text.0,
        "Occlusion culling {} (Press Space to toggle)",
        if app_status.occlusion_culling {
            "ON"
        } else {
            "OFF"
        }
    );
    assert_eq!(
        compute(Point {
            x: first_value_with_a_long_name,
            y: second_value_with_a_long_name
        }),
        expected
    );
    assert!(
        items
            .iter()
            .any(|item| item.name == expected_name && item.kind == ItemKind::Function),
        "missing {}",
        name
    );
    let nodes = children![(
        Node {
            width: px(50),
            height: px(50),
            border,
            margin: px(20).all()
        },
        BorderColor::all(RED)
    )];
    if x {
        assert!(
            resource_metrics.is_empty(),
            "No metrics should be exported as no new measurements were recorded since last collect."
        );
    }
}
