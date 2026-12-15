fn store() {
    config
        .durability()
        .parse()
        .map_err(|_| WriteError::Rejected(IggyError::InvalidOptionValue("durability".to_string())))?
        .unwrap_or_default();
    config.durability().parse().map_err(|_| {
        WriteError::Rejected(IggyError::InvalidOptionValue("durability".to_string()))
    })?;
    workspace
        .find()
        .check()
        .report_invalid_manifest(|_| project.with_workspace_mismatch(package_name.clone(), source))?
        .unwrap_or_default();
}
