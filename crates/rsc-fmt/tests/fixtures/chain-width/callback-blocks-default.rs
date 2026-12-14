fn events() {
    this.subscriptions.push(
        cx.subscribe(current_workspace_notifications, |this, _, cx| {
            this.event(cx)
        }),
    );
}
fn display_items() {
    if ready {
        if active {
            if visible {
                if selected {
                    display(
                        items.iter().map(|item| {
                            handle(selected_workspace_and_current_document_state, item)
                        }),
                    );
                }
            }
        }
    }
}
