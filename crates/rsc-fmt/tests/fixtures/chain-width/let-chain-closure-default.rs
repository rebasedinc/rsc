fn condition() {
    callback(|| {
        if active
            && let Some((active_item, active_editor)) = outline_panel
                .workspace
                .upgrade()
                .and_then(|workspace| workspace_active_editor(workspace.read(cx), cx))
        {
            show();
        }
    });
}
fn inline() {
    callback(|| {
        if active && let Some(x) = items.find(|item| item.valid()) {
            show();
        }
    });
}
