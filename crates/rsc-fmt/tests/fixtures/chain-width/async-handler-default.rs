fn f() {
    let mut requests = fake_server
        .set_request_handler::<LspExpandAbbreviation, _, _>(|_, _| async move { Ok(None) });
}
fn setup() {
    http_client
        .as_fake()
        .replace_handler(|_, _request| async move {
            Err(anyhow!("connection reset by peer").context("boom"))
        });
}
