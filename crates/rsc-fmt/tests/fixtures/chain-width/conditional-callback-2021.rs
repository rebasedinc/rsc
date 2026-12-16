mod editing {
    impl Editor {
        fn update(&self) {
            if enabled {
                for item in items {
                    if item.changed {
                        let len = old_text
                            .char_indices()
                            .rev()
                            .zip(new_text.chars().rev())
                            .find_map(
                                |((i, a), b)| {
                                    if a != b {
                                        Some(i + a.len_utf8())
                                    } else {
                                        None
                                    }
                                },
                            )
                            .unwrap_or(old_text.len());
                    }
                }
            }
        }
    }
}
