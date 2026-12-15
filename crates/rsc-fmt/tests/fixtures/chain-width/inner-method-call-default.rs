fn render() {
    outer(
        div().w_full().min_w_0().child(
            Label::new(current_application_display_name)
                .color(self.label_color.unwrap_or(Color::Default)),
        ),
    );
    outer(
        div()
            .w_full()
            .min_w_0()
            .child(Label::new(id).color(self.label_color.unwrap_or(Color::Default))),
    );
}
fn missing() {
    return Err(
        err.with_hint(ConfigurationError::MissingProjectConfigurationFile(
            req.clone(),
        )),
    );
}
fn invalid() {
    return Err(
        err.with_hint(ConfigurationError::UnexpectedProjectConfigurationFileFormat(req.clone()))
    );
}
