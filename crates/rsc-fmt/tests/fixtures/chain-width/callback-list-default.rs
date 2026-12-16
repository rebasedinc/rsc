fn settings(view: View) {
    if window.is_ready() {
        for group in setting_groups {
            if group.visible {
                for item in group.items {
                    settings_row(
                        view.name(),
                        context.settings().display_mode(),
                        &view_entity,
                        |settings| {
                            settings.show_validation_errors = !settings.show_validation_errors
                        },
                    );
                }
            }
        }
    }
}
