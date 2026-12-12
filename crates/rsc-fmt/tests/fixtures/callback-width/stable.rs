fn f() {
    if condition {
        if condition {
            if condition {
                if condition {
                    if condition {
                        if condition {
                            if condition {
                                if condition {
                                    if condition {
                                        if condition {
                                            if condition {
                                                if condition {
                                                    if condition {
                                                        button.icon_size(IconSize::Small).on_click(
                                                            cx.listener(
                                                                move |picker, _, window, cx| {
                                                                    picker
                                                                    .delegate
                                                                    .remove_worktree_from_window(
                                                                        &worktree_path,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            ),
                                                        )
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
