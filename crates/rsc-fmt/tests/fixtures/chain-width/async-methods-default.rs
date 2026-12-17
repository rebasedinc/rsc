fn fits() {
    if ready {
        if active {
            if visible {
                if focused {
                    if selected {
                        if enabled {
                            let subjects =
                                join_all(pending.into_iter().map(|(server_id, task)| async move {
                                    server
                                        .wait_for_pending_operations_and_sync_the_current_workspace(
                                        )
                                        .await
                                }));
                        }
                    }
                }
            }
        }
    }
}
fn retained() {
    if ready {
        if active {
            if visible {
                if focused {
                    if selected {
                        if enabled {
                            let subjects =
                                join_all(pending.into_iter().map(|(server_id, task)| async move {
                                    task.wait_for_pending_tasks_and_update_the_local_workspace_state(
                                    )
                                    .await
                                }));
                        }
                    }
                }
            }
        }
    }
}
fn inline() {
    let subjects = join_all(pending.into_iter().map(|(server_id, task)| async move {
        task.wait_for_all_pending_database_requests_and_update_the_current_project_configuration()
            .await
    }));
}
