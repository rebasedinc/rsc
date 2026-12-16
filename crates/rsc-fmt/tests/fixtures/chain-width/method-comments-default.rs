fn run() {
    Service::new()
        .add_plugins(DefaultPlugins)
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                first_system,
                second_system,
                refresh_view.when(is_ready()),
                change_speed::<1>.when(is_pressed(Key::Up)),
                change_speed::<-1>.when(is_pressed(Key::Down)),
                (read_data, update_state)
                    // Schedule the pair together.
                    .when(is_ready()),
            ),
        )
        .run();
}
