fn edit() {
    let output = editable_text
        .pending_edits
        .push((if keys.pressed(Key::Shift) {
            TextEdit::ShiftClickExtension
        } else {
            TextEdit::MoveToPoint
        })(local_pos));
}
