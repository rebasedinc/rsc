fn submit() {
    if ready {
        if active {
            if visible {
                listen(|event| {
                    start();
                    finish(event)
                })
                .detach_and_prompt_err(
                    "Cannot complete",
                    window,
                    cx,
                    |_, _, _| None,
                );
            }
        }
    }
}
fn cleanup() {
    initial
        .first()
        .second()
        .third()
        .detach_and_prompt_err("Cannot start", window, cx, |_, _, _| None)
}
fn close() {
    if ready {
        if active {
            if visible {
                if focused {
                    if selected {
                        if enabled {
                            handle
                                .work(|arg| {
                                    start();
                                    finish(arg)
                                })
                                .detach_and_prompt_err(
                                    "Failed to grant mic access",
                                    window,
                                    cx,
                                    |_, _, _| None,
                                );
                        }
                    }
                }
            }
        }
    }
}
