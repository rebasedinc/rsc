async fn connect() {
    let config_provider =
        create_connectors_config_provider(&ConnectorsConfig::Local(LocalConnectorsConfig {
            config_dir: directory.path().display().to_string(),
        }));
    let current_connector_configuration_for_workspace =
        create_connectors_config_provider(Config::Local(LocalConnectorsConfig {
            first: Some(Component {
                x: x_axis_parameter,
                y: y_axis_parameter,
                z: z_axis_parameter,
            }),
            ..Default::default()
        }))
        .await
        .expect("a connector is required for every single listed service");
}
