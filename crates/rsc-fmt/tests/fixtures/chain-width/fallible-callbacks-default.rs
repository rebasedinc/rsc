fn load() {
    let receipt: StandaloneInstallReceipt =
        serde_json::from_slice(&saved_data).with_context(|| {
            format!(
                "Failed to parse install receipt at {}",
                receipt_path.display()
            )
        })?;
    let receipt: StandaloneInstallReceipt = serde_json::from_slice(&previously_saved_data)
        .with_context(|| {
            format!(
                "Failed to parse install receipt at {}",
                receipt_path.display()
            )
        })?;
}
