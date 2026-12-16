fn entry() {
    store.extension_index.extensions.insert(
        Arc::from("xml-lsp"),
        remote_sync_entry(
            "xml-lsp",
            r#"
# Sample
A body on another line.
"#,
        ),
    );
}
