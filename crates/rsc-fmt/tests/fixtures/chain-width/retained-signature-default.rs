fn tick() {
    if ready {
        if open {
            if running {
                if visible {
                    if enabled {
                        if awake {
                            if active {
                                let tick =
                                    move |current_application_with_many_background_processes: &mut App,
                                          _wait: Option<Duration>|
                                          -> Result<Option<Duration>, AppExit> {
                                        start();
                                        finish()
                                    };
                            }
                        }
                    }
                }
            }
        }
    }
}
