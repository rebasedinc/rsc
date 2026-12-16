impl Store {
    fn partition(&self) {
        let (enabled_servers, disabled_servers): (HashMap<_, _>, HashMap<_, _>) =
            configured_servers
                .into_iter()
                .partition(|(_, entry)| entry.settings.enabled());
        let (enabled_servers, disabled_servers): (HashMap<_, _>, HashMap<_, _>) = available_servers
            .into_iter()
            .partition(|(_, entry)| entry.settings.enabled());
    }
}
