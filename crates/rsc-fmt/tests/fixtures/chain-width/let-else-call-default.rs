fn run() {
    let Some((trigger_anchor, _, server_to_query, buffer)) =
        find_specific_language_server_in_selection(
            editor,
            cx,
            is_rust_language,
            RUST_ANALYZER_NAME,
        )
    else {
        return;
    };
}
fn shorter() {
    let Some((trigger_anchor, _, server_to_query, buffer)) =
        find_specific_language_server_in_document(editor, cx, is_rust_language, RUST_ANALYZER_NAME)
    else {
        return;
    };
}
