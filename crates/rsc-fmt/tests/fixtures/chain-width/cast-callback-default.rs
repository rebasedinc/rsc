fn register() {
    if let Some(window) = cx.window() {
        if let Some(editor) = window.editor() {
            for drag in drags {
                let external_drag_payload_source_for_the_selection =
                    Box::new(move |value, window, cx| {
                        run(value, window, cx);
                        done()
                    }) as ExternalDragPayloadSource;
                let source = Box::new(move |value, window, cx| {
                    run(value, window, cx);
                    done()
                }) as ExternalDragPayloadSource;
            }
        }
    }
}
