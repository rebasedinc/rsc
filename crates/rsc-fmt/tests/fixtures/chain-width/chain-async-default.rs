fn send() {
    let sends = connections
        .iter_mut()
        .map(|(client_id, stream, session)| async move {
            log();
            do_work().await
        });
}
