fn output() {
    let options = FileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o755)
        as FileOptions<archive::filesystem::ExtendedFileOptions>;
    let plain = value as usize;
}
