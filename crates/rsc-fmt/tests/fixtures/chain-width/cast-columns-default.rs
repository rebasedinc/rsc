fn position() {
    let row = (position.y / line_height) as f64;
    if let Some(window) = cx.window() {
        if let Some(editor) = window.editor() {
            for event in events {
                if let Some(bounds) = editor.bounds() {
                    if bounds.contains(event.position) {
                        let display_row = (((event.position - gutter_hitbox.bounds.origin).y
                            / position_map.line_height)
                            as f64
                            + position_map.scroll_position.y)
                            as u32;
                        let corrected_indent_width = cmp::max(
                            suggested_line_indent.len as i32 + indent_delta,
                            current_line.len as i32,
                        )
                            as SelectedColumnOffsetInBuffer;
                    }
                }
            }
        }
    }
}
