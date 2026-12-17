async fn run() {
    task.wait_for_all_pending_background_database_requests_and_refresh_the_current_workspace_snapshot(
    )
    .await;
}
