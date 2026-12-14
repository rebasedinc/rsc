fn warn() {
    warn_user!(
        anyhow::Error::from(err)
            .context("Failed to validate the current lockfile")
            .as_ref()
    );
    warn_user!(
        anyhow::Error::from(err)
            .context(format!(
                "Failed to resolve pinned Python version {}",
                pin.to_canonical_string(),
            ))
            .as_ref()
    );
}
