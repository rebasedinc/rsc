fn check() {
    debug_assert!(
        self.wasm_types[trampoline_ty]
            .unwrap_func()
            .is_trampoline_type()
    );
    assert!(
        fs.record_watcher_diagnostics().unwrap().snapshot().watchers[0]
            .roots
            .is_empty()
    );
    assert!(
        trace
        .iter()
        .any(|s| s.is_valid())
        // Accept empty traces in tests.
        || cfg!(test)
    );
}
