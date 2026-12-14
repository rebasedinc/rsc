fn choose() {
    let model = SelectedModel::from_str(
        &std::env::var("ZED_AGENT_MODEL").unwrap_or("anthropic/claude-sonnet-4-6-latest".into()),
    )
    .unwrap();
    if enabled {
        if debug {
            let state = process(
                &client
                    .settings()
                    .lookup(key)
                    .save_as(current_user_configuration_directory),
            );
        }
    }
}
