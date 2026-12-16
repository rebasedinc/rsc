fn f() {
    div().size_full().track_focus(&self.focus_handle).child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                window.handle_input(&focus_handle, ElementInputHandler::new(bounds, view), cx);
            },
        )
        .size_full(),
    );
}
