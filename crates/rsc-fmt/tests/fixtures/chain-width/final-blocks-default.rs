async fn run() {
    timeout(budget, async {
        let ctx = Context { address, mode };
        execute(ctx).await
    })
    .await?;
    block_on(clock.clone(), async move {
        match next().await {
            Some(x) => run(x),
            None => stop(),
        }
    });
    schedule(worker_pool.current_background_task_priority(), async move {
        let ctx = Context { address, mode };
        execute(ctx).await
    });
    schedule(
        worker_queue.current_background_task_priority(),
        async move {
            let ctx = Context { address, mode };
            execute(ctx).await
        },
    );
}
