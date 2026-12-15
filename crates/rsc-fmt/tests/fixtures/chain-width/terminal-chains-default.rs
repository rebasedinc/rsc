fn loading() {
    if visible {
        view().size_full().flex_none().padded().rounded().child(
            div().size_full().with_animation(
                "loading",
                Animation::new(Duration::from_secs(3))
                    .repeat()
                    .with_easing(between(0.04, 0.24)),
                move |this, delta| this.bg(black().opacity(delta)),
            ),
        )
    }
}
fn controls() {
    root.child(
        view()
            .width(px(SCROLLBAR_WIDTH))
            .height_full()
            .flex_shrink()
            .background(theme)
            .relative()
            .child(
                // The thumb can move past the end.
                div()
                    .top(position)
                    .height(size)
                    .bg(color)
                    .rounded()
                    .absolute(),
            ),
    );
    commands.spawn(background_and_button()).observe(
        // Keep the callback with the control.
        move |event: On<Pointer<Click>>, mut buttons: Query<&mut Button>| {
            buttons.get_mut(event.target()).unwrap().active = true;
        },
    );
}
