fn inside_callback() {
    callback(|| {
        let operator_and_context_for_the_current_workspace_and_session =
            store.update(cx, |this, cx| {
                act();
                more();
            });
        let value = store.update(cx, |this, cx| {
            act();
            more();
        });
        if let Some((selected_point_in_current_editor, goal)) = (Motion::FirstNonWhitespace {
            display_lines: false,
        })
        .move_point(
            map,
            selection.start,
            selection.goal,
            None,
            &text_layout_details,
        ) {
            update();
        }
    });
}
fn handlers() {
    let (rebase, diff, language, language_registry, context) =
        this.read_with(cx, |this, cx| {
            refresh();
            this.snapshot()
        })??;
    let (rebase, diff, language, language_registry, context) = this.read_with(cx, |this, cx| {
        refresh();
        this.snapshot()
    });
    let (active_account, selected_workspace, workspace_config) =
        user.store.update(cx, |this, cx| {
            refresh();
            this.snapshot()
        });
    let (account, project, workspace, server, features, permissions) =
        store.read_with(cx, |store, cx| {
            (
                store.account,
                store.project,
                store.workspace,
                store.server,
                store.features,
                store.permissions,
            )
        })?;
    let project_subscription =
        cx.subscribe_in(&project, window, |view, _, event, window, cx| match event {
            Start => begin(),
            End => done(),
        });
    let message_decoder_and_metadata_provider_for_the_current_connection =
        connection.stream().map(|message| {
            record(message);
            process(message)
        });
    let notification_queue_and_pending_project_updates =
        register_handler(project, window, |view, event, cx| {
            view.notify(cx);
            update(event);
        });
    let (worktree_store, session): (Entity<WorkspaceWorktreeStore>, AnyProtoClient) = this
        .read_with(&cx, |this, _| {
            process();
            more();
        });
    self.perform(StorageOperation::Exists, |state, _| {
        match state.lookup(path) {
            Ok(_) => Ok(true),
            Err(error) => Err(error),
        }
    });
}
