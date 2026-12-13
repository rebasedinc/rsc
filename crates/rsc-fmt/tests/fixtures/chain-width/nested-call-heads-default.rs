fn decode() {
    return Err(ImageError::Unsupported(
        UnsupportedError::from_format_and_kind(
            ImageFormat::Dds.into(),
            UnsupportedErrorKind::GenericFeature(message),
        ),
    ));
}
fn apply() {
    Either::Right(Either::Right(requirements.into_iter().flat_map(
        move |requirement| self.apply_requirement(requirement, None),
    )))
}
