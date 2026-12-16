impl Viewer {
    fn update(&self) {
        if enabled {
            cx.update(|window, cx| {
                Ok(cx
                    .new(|cx| ImageView::new(image_item, current_workspace_view_model, window, cx)))
            })?
        }
    }
}
