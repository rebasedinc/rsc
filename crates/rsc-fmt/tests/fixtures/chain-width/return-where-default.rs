fn spawn_task<Fut, S>(
    future: Fut,
    schedule: S,
    metadata: RunnableMeta,
) -> (
    async_task::Runnable<RunnableMeta>,
    async_task::Task<Fut::Output, RunnableMeta>,
)
where
    Fut: Future + 'static,
    Fut::Output: 'static,
    S: async_task::Schedule<RunnableMeta> + Send + Sync + 'static,
{
    todo!()
}
fn spawn_without_result<Fut, S>(
    future: Fut,
    schedule: S,
    metadata: RunnableMeta,
    extra: Vec<async_task::Runnable<RunnableMeta>>,
) where
    Fut: Future + 'static,
    S: Send + Sync + 'static,
{
    todo!()
}
