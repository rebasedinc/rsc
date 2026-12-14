fn animation() {
    view.child(div().gap().size(minimum_editor_item_width).child(
        div().size_full().with_animation("loading-bg", |s| {
            log();
            apply(s)
        }),
    ));
    view.child(
        div()
            .gap()
            .size(width)
            .child(div().size_full().with_animation("loading-bg", |s| {
                log();
                apply(s)
            })),
    );
}
