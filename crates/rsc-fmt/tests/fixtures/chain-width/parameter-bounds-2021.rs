fn launch(
    func: impl Fn(&Registry, &mut Window, &mut App) -> Option<Box<ResultType>> + Send + Sync + 'static,
    ctx: &mut App,
) {
}
fn update(
    handler: impl FnOnce(&mut CurrentApplicationConfiguration, State, Entity<Message>) -> Result<()>
        + Send
        + 'static,
) {
}
fn accept(callback: impl FnOnce(Signal) + Send + 'static) {}
