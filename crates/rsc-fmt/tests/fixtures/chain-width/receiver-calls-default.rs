fn register() {
    if enabled {
        diagnostics.add(
            Diagnostic::new(SystemInformationDiagnosticsPlugin::PROCESS_CPU_USAGE).with_suffix("%"),
        );
        diagnostics.add(
            Diagnostic::new(SystemInformationDiagnosticsPlugin::PROCESS_MEM_USAGE)
                .with_suffix("GiB"),
        );
    }
}
fn metrics() {
    diagnostics
        .add(Diagnostic::new(SystemInformation::MEMORY_USAGE_IN_BYTES_TOTAL).with_suffix("GiB"));
    let path = ShaderRef::Path(
        AssetPath::from_path_buf(embedded_path!("color_material.wgsl")).with_source("embedded"),
    );
}
