fn prompt() {
    if visible {
        if selected {
            workspace
                .show_confirmation_dialog_in(window, cx, state, item, |_win, cx| Modal::new(cx));
        }
    }
}
