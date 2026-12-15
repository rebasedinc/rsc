fn texture() {
    match kind {
        Format::Unused => return Err(TextureError::Invalid(format!("{format:?}"))),
        _ => {
            return Err(TextureError::UnsupportedTextureFormat(format!(
                "unsupported value {name} for {path}: {error}"
            )));
        }
    }
}
