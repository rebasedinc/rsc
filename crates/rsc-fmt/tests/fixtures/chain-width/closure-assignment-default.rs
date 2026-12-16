impl Settings {
    fn update(&mut self) {
        if enabled {
            builder.update(|settings| {
                settings.show_indentation_hint = !settings.show_indentation_hint
            });
        }
    }
}
