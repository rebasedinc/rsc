fn branches() {
    set_size(
        if dir.x == 0. { half_depth.x } else { max },
        if dir.y == 0. { half_depth.y } else { max },
        if dir.z == 0. { half_depth.z } else { max },
    );
    positions(
        i + if ok {
            initial_horizontal_displacement
        } else {
            0
        } - j,
        0,
        k + if ok {
            initial_horizontal_displacement
        } else {
            0
        } + m,
    );
    fn_call(
        unsafe { read_entry_from_the_current_page(data.current_page(), data.offset()) },
        offset,
    );
    fn_call(offset, unsafe {
        read_entry_from_the_current_page(data.current_page(), data.offset())
    });
}
fn quoted() {
    prepare(
        settings,
        quote! {
            let info = #type_name::make();
            emit(info)
        },
    );
    prepare(
        settings,
        &json!({
            "name": user.name
        }),
    );
}
fn nested() {
    column()
        .id("view")
        .font(ui_font)
        .full_width()
        .full_height()
        .bg(cx.theme().colors().surface)
        .child(
            Button::new("current-mode", if self.paused { "Resume" } else { "Pause" })
                .style(ButtonStyle::Filled)
                .on_click(handle),
        )
        .fill()
}
