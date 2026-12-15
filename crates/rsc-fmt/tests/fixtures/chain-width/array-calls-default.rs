fn message() {
    template.icon(ashpd::desktop::Icon::with_names(&[
        "dialog-question-symbolic",
    ]));
    template.icon(ashpd::desktop::Icon::with_names(&["dialog-question"]));
    prepare(ashpd::desktop::Icon::with_names([
        icon_identifier_for_dialog,
    ]));
}
fn handler() {
    Some(
        app.background_executor().spawn(crashes::init(
            InitCrashHandler {
                id,
                binary: "editor".to_string(),
                commit: revision
                    .as_ref()
                    .map(|sha| sha.full())
                    .unwrap_or_else(|| "missing".to_owned()),
            },
            extra,
            move |duration| background.timer(duration),
        )),
    )
}
fn entry() {
    let item = Widget {
        label: configured_text_value_for_the_selected_item_in_the_main_navigation_window_on_startup
            .iter()
            .collect(),
        id,
        name,
    };
}
