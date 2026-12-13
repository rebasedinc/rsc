fn remove() {
    match package.kind {
        PackageKind::Registry(_) | PackageKind::DirectDownload(_) => Ok(
            package_store::remove_installation(package.path(), &package, &layout)?,
        ),
        PackageKind::Local(_) => Ok(package_store::remove_installation(
            package.path(),
            &package,
            &layout,
        )?),
    }
}
fn convert() {
    match request {
        Request::ConvertSettings(Format::Text, Options::Small) => Ok(api::convert_options::<Self>(
            value,
            &options,
            &error_handling,
        )??),
        Request::ConvertSettings(Format::Text, Options::Medium) => Ok(
            api::convert_options::<Self>(value, &options, &error_handling)??,
        ),
        _ => other,
    }
}
