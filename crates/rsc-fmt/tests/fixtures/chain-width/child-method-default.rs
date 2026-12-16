fn tabs() {
    view.flex_none()
        .child(
            TabBar::new("unpinned_tab_bar").child(self.render_unpinned_tabs_container(
                unpinned_tabs,
                tab_count,
                cx,
            )),
        )
        .into_element();
}
