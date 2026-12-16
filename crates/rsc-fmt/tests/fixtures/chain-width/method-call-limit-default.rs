fn connect() {
    worker.pending_connections.insert(
        crate::network::Connection::from_pending_session_parameters(connection),
    )?;
    worker
        .pending_connections
        .insert(crate::networks::Connection::from_pending_session_parameters(connection))?;
}
