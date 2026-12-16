impl Editor {
    fn press(&mut self) {
        if active {
            editable_text
                .pending_edits
                .push(if keys.pressed(Key::Shift) {
                    TextEdit::ShiftClickExtension
                } else {
                    TextEdit::MoveToPoint
                }(local_pos));
            let next = match state {
                Ready => read,
                _ => wait,
            }(source);
            let worker = {
                prepare();
                build
            }(context);
        }
    }
}
