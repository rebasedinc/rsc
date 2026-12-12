fn f() {
    app.add_systems(
        Update,
        (
            #[cfg(test)]
            run_test,
            #[cfg(unix)]
            run_unix,
        ),
    );
    app.init_gizmo_group::<LongGroupName>().add_systems(
        Update,
        (
            draw_a,
            draw_b.run_if(|cfg: Res<Config>| cfg.config::<A>().1.long_name),
        ),
    );
}
