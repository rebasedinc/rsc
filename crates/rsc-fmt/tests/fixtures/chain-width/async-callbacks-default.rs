fn receive() {
    client_builder(name, dispatch_tx).connect_with(
        id,
        move |connection: ConnectionTo<Agent>| async move {
            handle(connection);
            finish().await
        },
    );
}
fn install() {
    this.api
        .install(id, move |event, cx| async move { work(event, cx).await });
    this.api
        .install(current_session, move |event, cx| async move {
            work(event, cx).await
        });
}
