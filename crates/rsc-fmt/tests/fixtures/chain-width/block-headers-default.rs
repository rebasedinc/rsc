fn f() {
    self.raw_window_handles
        .read()
        .iter()
        .for_each(|handle| unsafe {
            PostMessageW(Some(handle.as_raw()), message, wparam, lparam).log_err();
        });
    self.foreground_executor()
        .spawn(async { unsafe { PostQuitMessage(0) } })
        .detach();
}
fn lookup() {
    self.get_column(component_id)
        .map(|col| unsafe { col.changed_ticks.get_unchecked(row.index()) });
}
