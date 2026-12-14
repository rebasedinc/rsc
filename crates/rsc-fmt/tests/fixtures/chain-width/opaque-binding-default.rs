fn fields() {
    let fields: Punctuated<ConfigField, Token![,]> =
        contents.parse_terminated(ConfigField::parse, Token![,])?;
    let stream: StreamDetails =
        invoke(&mcp_client, "create_stream", Some(json!({"name": name}))).await;
}
