fn dispatch() {
    if active {
        if active {
            if active {
                project_subscriptions.push(cx.subscribe_in(
                    project,
                    window,
                    |editor, _, event, window, cx| match event {
                        Event::Refresh => { // clear the cache
                        }
                        Event::Click => run(editor, cx),
                    },
                ));
            }
        }
    }
}
fn send() {
    log.push(cx.subscribe_in(
        project,
        window,
        |editor, _, event, window, cx| match event {
            Event::Refresh => { // clear the cache
            }
            Event::Click => run(editor, cx),
        },
    ));
}
