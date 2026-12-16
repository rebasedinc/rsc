cfg_select! {
    all(
        feature = "profiling",
        target_arch = "x86_64",
        any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux",
        ),
    ) => { enable!(); }
    _ => {}
}
