fn check() {
    state.read_with(cx, |state, cx| {
        assert!(
            sidebar
                .contents
                .notified_terminals
                .contains(&build_terminal_id)
        );
        assert!(sidebar.contents.entries.iter().any(|entry| {
            matches!(entry, WorkItem::Document(file) if file.owner.id == owner_id && file.metadata.has_notification)
        }));
    });
    state.read_with(cx, |state, cx| {
        assert!(
            sidebar
                .contents
                .notified_terminals
                .contains(&build_terminal_id)
        );
        assert!(sidebar.contents.entries.iter().any(|entry| {
            matches!(entry, WorkItem::Document(file) if file.metadata.has_notification)
        }));
    });
    runtime.block_on(async {
        let data = json!({
            "items": [{"index": {"status": 429, "error": {"type": "rejected_execution_exception"}}}],
        });
        assert_eq!(
            state.documents_indexed,
            if permanent_rejection { 2 } else { 3 }
        );
    });
}
