fn check() {
    assert!(
        log_store
            .read_with(cx, |store, _| store
                .language_servers
                .get(&server_key)
                .and_then(|state| state.server()))
            .is_none()
    );
    assert!(
        terminal
            .read_with(&cx, |terminal, _| terminal
                .last_content
                .selection_text
                .clone())
            .is_some_and(|text| !text.is_empty()),
    );
}
