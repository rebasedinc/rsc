fn f() {
    if active {
        let show_indent_guides =
            if matches!(mode, EditorMode::SingleLine | EditorMode::Minimap { .. }) {
                Some(false)
            } else {
                None
            };
        let ready = matches!(mode, EditorMode::Compact { .. });
    }
}
