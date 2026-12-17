fn read() {
    if let Err(error) =
        poll_github_with_shutdown(output_dir, branch, interval_ms, shutdown_rx, cache).await
    {};
    if let Err(error) =
        poll_github_with_shutdown(output_dir, branch, interval_secs, shutdown_rx, cache).await
    {
    };
    if ready {
    } else if waiting {
    } else {
    }
}
async fn receive() {
    while poll_github_with_shutdown(output_dir, branch, interval_in_millis, shutdown_rx, cache)
        .await
    {}
    if ready {
        for x in
            poll_github_with_shutdown(output_dir, branch, interval_in_millis, shutdown_rx, cache)
                .await
        {}
    }
}
fn run() {
    while
        request_listener_has_unprocessed_events_for_the_current_workspace_and_all_of_its_dependents
    {
    }
    if ready {
        if request_listener_has_unprocessed_events_for_the_current_workspace_and_all_of_its_dependents
        {
        }
    }
}
fn load() {
    let loaded = store::apply_pending_changes(
        if let Some(batch) = queue.read_pending_changes_for_workspace(cx, workspace) {
            apply(batch);
        },
    );
    let result = store::apply_pending_changes_to_workspace(
        if let Some(batch) = queue.pending_for_workspace(cx) {
            apply(batch);
        },
    );
    Ok(
        match server.current_connection_for_active_workspace(cx, workspace) {
            Some(conn) => conn,
            None => return Err(Closed),
        },
    )
}
