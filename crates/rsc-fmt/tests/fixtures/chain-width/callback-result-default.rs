fn start() {
    fn activate(
        data: impl Fn(&mut Item, &mut Store<Msg>, &mut Abc) -> Option<CurrentApplicationConfiguration>,
        cx: &mut App,
    ) {
    }
}
fn schedule() {
    fn spawn(
        f: Box<
            dyn FnOnce(
                    Executor,
                )
                    -> Pin<Box<dyn Future<Output = Box<dyn Any + Send + Sync>> + 'static>>
                + Send
                + 'static,
        >,
    ) {
    }
}
fn run(
    f: impl FnOnce(
        Message,
        Handle,
        Context,
        Engine,
    ) -> Pin<Box<dyn Future<Output = Box<dyn Any + Send + Sync>> + 'static>>,
) {
}
