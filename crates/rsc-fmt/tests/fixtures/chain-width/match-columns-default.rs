fn dispatch() {
    if ready {
        cx.subscribe_in(
            code_cell,
            window,
            move |this, _cell, event, window, cx| match current_event {
                Event::Message(m) => forward(m),
                _ => ignore(),
            },
        );
        cx.subscribe_in(code_cell, window, move |this, _cell, event, window, cx| {
            match incoming_event {
                Event::Message(m) => forward(m),
                _ => ignore(),
            }
        });
        cx.subscribe_in(code_cell, window, move |this, _cell, event, window, cx| {
            match incoming_event {
                Event::Message(m) => forward(m),
                _ => ignore(),
            }
        });
    }
}
