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
fn encode() {
    Some(Output::Record(crate::encoding::convert_to_compact::<
        crate::encoding::CompactRepresentation,
    >(value)?));
}
fn load() {
    Some(Output::Record(
        crate::encoding::convert_to_compact_representation::<crate::encoding::CompactRepresentation>(
            value,
        )?,
    ));
}
