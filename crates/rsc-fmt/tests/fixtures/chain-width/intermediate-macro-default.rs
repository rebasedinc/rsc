fn rows() {
    column()
        .spaced()
        .children(vec![
            row(
                "First",
                widget(Options {
                    active: true,
                    default_style: true,
                    visible: true,
                }),
            ),
            row("Second", other()),
        ])
        .finish()
        .into_view();
    column().spaced().children(vec![a, b]).finish();
}
