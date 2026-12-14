fn timeout() {
    let minimum_wait_before_restarting_the_service =
        Duration::from_secs(if cfg!(debug_assertions) { 5 } else { 60 });
    let missing = local_configuration_with_a_long_variable
        .headers
        .get(if keys { key } else { default });
}
