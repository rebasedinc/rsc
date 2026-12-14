fn initialize() {
    let engine = Engine::new(
        config
            .to_wasmtime()
            .debug_adapter_modules(input.arbitrary()?),
    )
    .unwrap();
    let len = u64::try_from(
        store
            .require_gc_store()?
            .as_gc_store_mut()
            .gc_heap_byte_size(),
    )
    .unwrap();
}
