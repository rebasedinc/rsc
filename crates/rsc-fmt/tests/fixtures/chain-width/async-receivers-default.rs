fn f0() {
    Some(cx.background_executor().spawn(async move {
        task.await
            .into_iter()
            .filter_map(|item| Some(Item::new(item)))
            .collect()
    }));
}
fn f1() {
    cx.foreground_executor().spawn(async move {
        response_rx
            .await
            .unwrap_or_else(|_| Response::new(Action::Cancel))
    });
}
fn f2() {
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(async move {
            let _ = tx.send(10).await;
        });
}
fn f3() {
    let _drain = cx
        .executor()
        .spawn(async move { while outgoing_rx.next().await.is_some() {} });
}
fn f4() {
    async move {
        Ok(self
            .load_credentials()
            .unwrap_or_default()
            .get(url)
            .cloned())
    }
    .boxed();
}
fn f5() {
    if guard {
        if guard {
            if guard {
                let query_files = async {
                    Ok(discover_query_files(fs.clone(), &language_path)
                        .await
                        .log_err())
                };
            }
        }
    }
}
