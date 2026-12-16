fn start() {
    if active {
        if ready {
            tokio::spawn(async move { coordinator.run(|_, _token| async { Ok(()) }).await })
        }
    }
}
fn wait() {
    async move {
        coordinator
            .run(|_, _token| async {
                first();
                second()
            })
            .await
    }
}
