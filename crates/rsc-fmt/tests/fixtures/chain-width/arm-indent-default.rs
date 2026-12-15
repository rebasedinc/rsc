fn connect() {
    if ready {
        let (connection, status_fut) = match futures::future::select(connection_rx, status_fut)
            .await
        {
            futures::future::Either::Left((connection, status_fut)) => (connection?, status_fut),
            _ => retry(),
        };
        let (connection, status_fut) =
            match futures::future::select(connection_rx, status_fut).await {
                Either::Left((connection, status_fut)) => (connection?, status_fut),
                _ => retry(),
            };
    }
}
