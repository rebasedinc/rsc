fn widget() {
    top.child(div().gap().size(minimum_editor_container_width).child(
        Widget::new(name).with_options(Options {
            style,
            config,
            items: collection.clone(),
            active,
        }),
    ));
}
