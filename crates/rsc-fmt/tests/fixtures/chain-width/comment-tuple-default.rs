fn setup() {
    app.add(Setup, init)
        // Register the update tasks.
        .add_systems(
            Update,
            (setting_button::<Quality>.run_if(in_state(MenuState::SettingsDisplay)),),
        )
        .run();
}
