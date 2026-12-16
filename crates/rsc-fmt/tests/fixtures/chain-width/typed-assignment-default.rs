mod settings {
    impl Preferences {
        fn edit(&mut self) {
            if ready {
                for window in windows {
                    if enabled {
                        for view in views {
                            if view.visible {
                                cx.update_default_global(
                                    |show_warnings: &mut ShowWarningsOn, _| show_warnings.0 = true,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
