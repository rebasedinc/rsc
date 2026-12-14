fn origin() {
    if active {
        if visible {
            let origin_y =
                screen_frame.size.height - visible_frame.origin.y - visible_frame.size.height
                    + screen_frame.origin.y;
            let height = screen_frame.size.height - visible_frame.size.height;
        }
    }
}
