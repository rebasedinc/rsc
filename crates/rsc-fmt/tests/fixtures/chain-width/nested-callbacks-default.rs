fn callbacks() {
    workspace.install(
        Box::new(cx.new(|cx| {
            let pane = Pane::new(cx);
            pane.focus(cx);
            pane
        })),
        window,
        cx,
    );
    add(
        id,
        create(|| {
            make(/* current */ source)
        }),
    );
    add(
        id,
        create(|| {
            make(
                // Local assets only.
                source,
            )
        }),
    );
    add(id, create(|| {}));
    add(
        id,
        make(window, cx, move |v| {
            if let Some(f) = v {
                f()
            }
        }),
    );
    add(id, move |v| if v { 0 } else { 2 });
}
