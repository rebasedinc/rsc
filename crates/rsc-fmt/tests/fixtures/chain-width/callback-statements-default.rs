fn handle() {
    if ready {
        if enabled {
            if valid {
                if active {
                    pending_autosave.fire_new(
                        document,
                        window,
                        cx,
                        move |workspace, window, cx| {
                            Pane::autosave_item(&item, workspace.project().clone(), window, cx)
                        },
                    );
                    this.update_settings(
                        requested_configuration_for_the_session,
                        cx,
                        |setting, value| setting.vim_mode = Some(value),
                    );
                }
            }
        }
    }
}
