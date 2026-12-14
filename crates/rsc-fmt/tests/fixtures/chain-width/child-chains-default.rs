fn render() {
    this.child(
        h_flex().justify_center().child(
            Label::new(translation.catalogue.selected_item.description_text.clone())
                .color(Color::Muted),
        ),
    );
    this.child(h_flex().justify_center().child(
        Label::new(translation.catalogue.selected_item.description.clone()).color(Color::Muted),
    ));
}
fn paint() {
    window.child(
        div().grow().background(
            linear_gradient(
                degrees,
                linear_color_stop(red, 0.),
                linear_color_stop(blue, 1.),
            )
            .color_space(space),
        ),
    );
}
