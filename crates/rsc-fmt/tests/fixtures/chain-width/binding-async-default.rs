fn handle() {
    let mut pending_request_handler =
        cx.set_request_handler::<GotoTypeDefinition, _, _>(move |url, _, _| async move {
            let request = read(url).await;
            send(request).await
        });
    let (index_content, index_metadata, extensions_metadata) =
        cx.foreground_executor().block_on(async {
            let b = read().await?;
            Ok(b)
        });
}
