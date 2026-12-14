fn open() {
    if ready {
        if selected {
            if active {
                listen(|event| {
                    start();
                    finish(event)
                })
                .detach_and_prompt_error(
                    requested_action,
                    window,
                    cx,
                    |_, _, _| None,
                );
                render(|cx| {
                    handle();
                    work()
                })
                .on_mouse_up(
                    MouseButton::SecondaryButton,
                    move |event, window, cx| {
                        handle();
                        work()
                    },
                );
                start(|event| {
                    handle();
                    work()
                })
                .then(first, callback);
            }
        }
    }
}
