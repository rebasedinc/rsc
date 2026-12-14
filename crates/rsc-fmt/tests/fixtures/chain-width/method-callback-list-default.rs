fn paint() {
    view.child(
        Label::new(&dap.name).when_some(variable_color.highlight_foreground, |this, color| {
            this.color(Color::from(color))
        }),
    );
}
