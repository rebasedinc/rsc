impl A {
    pub fn read<
        T: Send + 'static,
        F: FnOnce(&mut Store<T>) -> Pin<Box<dyn Future<Output = Result<()>> + Send + '_>>
            + Send
            + 'static,
    >(
        &self,
    ) {
    }
}
fn copy<
    T: Send
        + Sync
        + Trait<crate::records::CompletedTransactionDescriptor>
        + Extend<usize>
        + IntoIterator<Item = Row>,
>(
    v: T,
) {
    run(v)
}
