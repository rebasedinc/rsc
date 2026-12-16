fn f() {
    self.matches.push_new_matches(
        project.worktree_store(),
        cx,
        self.history_items.iter().filter(|history_item| {
            project
                .worktree_for_id(history_item.project.worktree_id, cx)
                .is_some()
                || project.is_local()
                || project.is_via_remote_server()
        }),
        self.currently_opened_path.as_ref(),
    );
    div().size_full().child(div().with_animation(
        "repeating-animation",
        animation,
        move |this, delta| {
            rendered_deltas.borrow_mut().push(delta);
            this
        },
    ))
}
