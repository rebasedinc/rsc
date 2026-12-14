fn subscribe() {
    this.subscriptions.push(cx.subscribe_in(
        current_workspace,
        window,
        |this, _, e, window, cx| match e {
            Start => run(),
            End => stop(),
        },
    ));
}
fn visit() {
    open(
        active_workspace_for_the_current_window,
        &mut |this, _, cx| {
            cx.act();
            finish();
        },
    );
}
fn map() {
    Ok(source.items().map(|item| {
        item.process(configuration_for_the_selected_workspace_and_the_active_text_view)
    }));
}
fn cast() {
    display(
        map.data
            .active_workspace_and_current_selection_id
            .method(input) as u32,
    );
}
fn resolve() {
    if active {
        if open {
            if ready {
                let range =
                    snapshot.buffer_anchor_range_to_anchor_range(resolved_conflict.range)?;
            }
        }
    }
}
fn update() {
    let current_workspace_and_selected_items = store.read().update(|this, cx| {
        (
            this.field.clone(),
            this.a,
            this.b,
            this.c,
            this.d,
            this.extra,
            this.data,
            this.end,
        )
    });
}
