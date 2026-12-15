fn predicates() {
    assert!(entries.iter().any(|e| matches!(
            e,
            ListEntry::Separator(s) if s == "All"
        )));
    assert!(
            this.recent_project_history_iter(cx)
                .any(|(project_path, abs_path)| {
                    project_path.path == Arc::from(rel_path("test/config.txt"))
                        && abs_path == Some(PathBuf::from(path!("/src/test/config.txt")))
                })
        );
    assert!(
            context
                .source
                .shared
                .mutate_registry(|registry| registry.revoke(
                    FIRST_CONFIG,
                    "unavailable".to_string(),
                    1
                ))
        );
}
fn widths() {
    assert!(
        cx.workspace(|workspace, _, cx| workspace.active_modal::<ProjectDetails>(cx).is_some())
    );
    assert!(
        buffer.contains(
            "The configuration for the current project is unavailable for this operation."
        )
    );
    assert!(
            schema_ty.content().matches(
                module
                    .imports()
                    .nth(0)
                    .unwrap()
                    .ty()
                    .unwrap_global()
                    .content()
            )
        );
}
