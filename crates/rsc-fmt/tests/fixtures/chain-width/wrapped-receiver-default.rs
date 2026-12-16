fn f() {
    let endpoint_id = registered
        .json::<Value>()
        .await
        .expect("the response must be json")["endpoint_id"]
        .as_str()
        .expect("the response must carry the endpoint id")
        .to_string();
}
fn layout() {
    [resource
        .into_bind_group_layout_entry_builder()
        .build(0, visibility)]
}
