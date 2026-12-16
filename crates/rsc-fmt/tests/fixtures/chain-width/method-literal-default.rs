async fn receive() {
    let response = self
        .out_rx
        .recv()
        .await
        .ok_or_else(|| wasmtime::format_err!("Premature close of debugger channel"))?;
    let response = channel
        .recv()
        .ok_or_else(|| wasmtime::format_err!(r#"x"#))?;
}
