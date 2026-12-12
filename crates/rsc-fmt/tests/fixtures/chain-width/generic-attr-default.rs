fn run(
    #[cfg(all(feature = "dlss", not(feature = "force_disable_dlss")))] dlss_supported: Option<
        Res<DlssSuperResolutionSupported>,
    >,
    another: u32,
) {
}
