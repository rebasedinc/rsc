fn example() {
    if ready {
        let configured_servers =
            join_all(enabled_servers.into_iter().map(|(id, settings_entry)| {
                let entry = convert(id, settings_entry);
                convert_entry(entry)
            }))
            .await
            .into_iter()
            .filter_map(|(id, config)| config.map(|config| (id, config)))
            .collect::<HashMap<_, _>>();
    }
}
