fn colors() {
    let mut resize_divider = divider.w(px(RESIZE_DIVIDER_WIDTH)).h_full().bg(cx
        .theme()
        .colors()
        .border
        .opacity(0.8));
    let mut resize_divider = divider
        .w(px(RESIZE_DIVIDER_WIDTH))
        .h_full()
        .set(cx.theme().colors().border.opacity(0.8));
}
