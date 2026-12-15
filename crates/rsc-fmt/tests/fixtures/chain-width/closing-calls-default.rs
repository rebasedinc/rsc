fn check_menu() {
    menuable(Menu::new("Mode").items(
        [
            Item::action(ViewMode::List, Toggle).checked(
                preferences.selected_view_for_the_current_workspace_and_platform == current,
            ),
            Item::action(ViewMode::Grid, Toggle),
        ],
    ));
    outer(cache.ready().set(
        controls.focus().finalize(
            automatically_chosen_identifier_for_the_previously_focused_window_or_fallback,
        ),
    ));
}
fn callbacks() {
    if ready {
        if pending {
            this.child(
                v_flex()
                    .children(rows.iter().map(|row| {
                        render(active_item_for_current_project, row, this.work, window)
                    })),
            );
            view.children(
                self.outputs.iter().map(|output| {
                    div().children(output.content(active_item_for_current_project, cx))
                }),
            );
        }
    }
}
