fn record() {
    let span = tracing::span!(
        tracing::Level::TRACE,
        "wit-bindgen export",
        module = "default",
        function = "create",
    );
    record!(name = key, tag = "world",);
    record!(name = value, status = ok);
}
