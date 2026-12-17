async fn finish() {
    task.wait_for_queued_background_database_requests_and_update_the_current_project_configuration(
    )
    .await;
    task.wait_for_pending_background_database_requests_and_update_the_current_project_configuration(
    )
    .await;
}
