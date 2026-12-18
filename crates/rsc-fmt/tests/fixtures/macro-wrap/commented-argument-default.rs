fn specialize() {
    let vertex_layout = VertexBufferLayout::from_vertex_formats(
        VertexStepMode::Vertex,
        vec![
            // position
            VertexFormat::Float32x3, // uv
            VertexFormat::Float32x2, // size
            VertexFormat::Float32x2, // border widths
            VertexFormat::Float32x4, // border radius
            VertexFormat::Float32x4,
        ],
    );
    insert(
        1,
        vec![
            // first
            1, 2, 3,
        ],
    );
    insert(1, vec![1, 2, 3]);
    let fixed = tree(vec![
        KeyBinding::new("ctrl-alt-down", TestAction, Some("Picker > Editor")), // overlay loaded last:
        KeyBinding::new("ctrl-alt-down", TestAction, Some("Editor")),
    ]);
}
