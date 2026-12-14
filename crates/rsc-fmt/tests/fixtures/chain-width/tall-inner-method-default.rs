fn execute() {
    return async_store.block_on(func.call_async(
        &mut self.core_store,
        &values,
        &long_output_buffers,
    ));
}
