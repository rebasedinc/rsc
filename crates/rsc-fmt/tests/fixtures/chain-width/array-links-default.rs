fn panels() {
    panel.child(
        div().bg(rgb(0xffd4a8)).flex().flex_row().children([
            button()
                .id("toggle")
                .child(if let Some(track) = &self.microphone_track {
                    track.label()
                } else {
                    default_label()
                })
                .on_click(handler),
            button().id("cancel"),
        ]),
    );
    panel.child(div().children([button().id("ok"), button().id("cancel")]));
}
