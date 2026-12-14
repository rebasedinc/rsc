fn events() {
    target
        .pending_edits
        .push(if keys.pressed(KeyboardKey::RightShift) {
            TextEdit::ShiftClickExtension
        } else {
            TextEdit::Click
        });
    target
        .pending_edits
        .push(if ready { first } else { second });
}
