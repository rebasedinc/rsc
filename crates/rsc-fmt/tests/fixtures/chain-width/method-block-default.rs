async fn maintain() {
    if enabled {
        if ready {
            let task = async move {
                cache
                    .do_run_pending_tasks(timeout, repeats, batch_size)
                    .await
            }
            .boxed()
            .shared();
            let the_completed_task_before_the_next_scheduled_update =
                async move { value }.boxed().shared();
        }
    }
}
