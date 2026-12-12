fn f() {
    let (first_downsample_depth_pipeline, second_downsample_depth_pipeline, third_pipeline) =
        (if sample_count > 1 {
            (first, second, third)
        } else {
            (other, other2, other3)
        });
    let adapter =
        |server_name: &'static str, capabilities: &lsp::ServerCapabilities| FakeLspAdapter {
            name: server_name,
            capabilities: capabilities.clone(),
        };
    let (key, declared_type, current_directory, full_path_filename, path_positions) =
        match &path_match {
            A => go!(),
            B => foo(),
        };
}
