fn options() {
    let force_fallback_adapter = std::env::var("WGPU_FORCE_FALLBACK_ADAPTER")
        .map_or(options.force_fallback_adapter, |v| {
            !(v.is_empty() || v == "0" || v == "false")
        });
    let enabled = options.map_or(options.default, |v| !(v.is_empty() || v == "0"));
}
