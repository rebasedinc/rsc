fn build() {
    if ready {
        Task::ready(Some(cx.new(|cx| {
            Self::new(self.thread.clone(), self.workspace.clone(), window, cx)
        })))
    }
}
fn build_short() {
    if ready {
        if enabled {
            if valid {
                Task::ready(Some(
                    cx.new(|cx| Self::new(active_workspace_configuration, window, cx)),
                ))
            }
        }
    }
}
