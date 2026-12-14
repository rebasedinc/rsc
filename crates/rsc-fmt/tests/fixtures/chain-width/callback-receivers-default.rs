fn button() {
    view.on_click(
        cx.listener(|this, _, window, cx| this.reset_current_application_settings(window, cx)),
    );
    view.on_click(cx.listener(|this, _, window, cx| this.reset(window, cx)));
    view.on_action(
        cx.listener(|this, _: &menu::Confirm, window, cx| this.show_context_options(cx)),
    );
}
