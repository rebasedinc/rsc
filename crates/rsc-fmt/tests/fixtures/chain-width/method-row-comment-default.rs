fn install() {
    app.add_systems(
        Enter,
        (prepare, show, refresh, enable_entities_on_enter).in_set(Transition::Enter),
    )
    // Remove the state after exit.
    .add_systems(
        Exit,
        (disable, hide, remove_entities_on_exit).in_set(Transition::Exit),
    )
    .run();
}
