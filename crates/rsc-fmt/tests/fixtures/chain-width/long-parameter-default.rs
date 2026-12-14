fn visit() {
    if ready {
        if open {
            if running {
                if visible {
                    if enabled {
                        if awake {
                            if active {
                                let tick = move |current_application_with_multiple_background_processes,
                                                 y| {
                                    work();
                                    finish();
                                };
                            }
                        }
                    }
                }
            }
        }
    }
}
