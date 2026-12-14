fn load() {
    let t = data.map(|item| {
        item.run(configuration_for_the_selected_workspace_and_the_active_text_view_buffer)
    })?(x)?;
    service
        .process(request_from_the_selected_workspace)
        .unwrap()(data)
    .unwrap();
    let result = service.process(request_for_the_selected_workspace).unwrap()(data).unwrap();
    self.store.select_row_bound::<(&str, &str), String>(
        "SELECT value FROM scoped_kv_store WHERE namespace = (?) AND key = (?)",
    )?((self.namespace, key))
    .context("failed")
}
