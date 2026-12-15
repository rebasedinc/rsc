fn entry() {
    if ready {
        if active {
            if visible {
                if focused {
                    if selected {
                        if enabled {
                            if open {
                                if loaded {
                                    if current {
                                        window
                                            .entry(
                                                "Open Local Folders",
                                                Some(open_action.boxed_clone()),
                                                {
                                                    let ws = handle.clone();
                                                    move |window, cx| open(ws.clone(), window, cx)
                                                },
                                            )
                                            .next();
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
fn menu() {
    if ready {
        menu.items()
            .entry("Settings", Some(open_action.boxed_clone()), {
                let ws = handle.clone();
                move |window, cx| open(ws.clone(), window, cx)
            });
    }
}
fn playback() {
    let receive_task = self.executor.spawn_with_priority(Priority::RealtimeAudio, {
        let source = source.clone();
        async move {
            while let Some(frame) = stream.next().await {
                source.receive(frame);
            }
        }
    });
}
