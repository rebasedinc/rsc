fn render() {
    div().size_full().bg(color).child(
        uniform_list(
            "items",
            50,
            cx.processor(|this, range, window, cx| {
                let items = make_items(range);
                items
            }),
        )
        .h_full(),
    );
    div()
        .size_full()
        .bg(color)
        .child(items("entries", 50, cx).h_full());
}
