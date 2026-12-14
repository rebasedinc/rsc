fn tabs() {
    top.child(
        TabBar::new("watcher-tabs").children(WatcherTab::ALL.map(|tab| {
            Tab::new(tab.label())
                .position(tab.position())
                .on_click(cx.listener(|a| apply(a)))
                .selected(tab.index() == ix)
        })),
    );
}
