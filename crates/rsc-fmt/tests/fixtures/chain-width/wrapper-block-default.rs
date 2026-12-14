fn actions() {
    view.child(
        Button::new("backup-and-migrate", "Backup and Update").on_click({
            let value = state.clone();
            move |event| act(value, event)
        }),
    );
    view.child(Button::new("cancel-modal", "Cancel").on_click(cx.listener({
        let value = state.clone();
        move |event| act(value, event)
    })));
    view.child(Button::new("ok", "OK").on_click({
        let x = value;
        move |_| act(x)
    }));
}
