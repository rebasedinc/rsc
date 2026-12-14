fn encode() {
    let body = form_encode(&[
        ("client_id", GITHUB_COPILOT_CLIENT_ID),
        ("scope", DEVICE_CODE_SCOPE),
    ]);
    let (result, pending) = keymap.bindings_for_input(
        &[Keystroke::parse("ctrl-a").unwrap()],
        &[
            KeyContext::parse("pane").unwrap(),
            KeyContext::parse("editor").unwrap(),
        ],
    );
    let multi_buffer_source_range_anchors =
        multi_buffer_snapshot.text_anchors_to_visible_anchors([
            item.source_range_for_text.start,
            item.source_range_for_text.end,
        ]);
}
