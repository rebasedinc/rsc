fn f() {
    let selected_render_pipeline_query_set =
        if features.contains(Features::PIPELINE_STATISTICS_QUERY) {
            log!(value);
            make_pipeline()
        } else {
            fallback
        };
    let package_tiebreaker = if let Some(tiebreaker) = self.virtual_package_tiebreaker.get(package)
    {
        *tiebreaker
    } else {
        debug_assert!(
            false,
            "Package not registered in prioritization: {package:?}"
        );
        other
    };
    let trusted_requirements_for_the_pinned_package =
        if matches!(hasher.verification(), HashVerification::Required(_)) {
            lookup()
        } else {
            fallback
        };
}
