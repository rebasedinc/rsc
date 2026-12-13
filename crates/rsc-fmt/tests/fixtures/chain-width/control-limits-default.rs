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
fn timestamp() {
    if ready {
        match parse() {
            Ok(span) => {
                let now = if let Ok(test_time) =
                    std::env::var("UV_INTERNAL__TEST_CURRENT_TIMESTAMP")
                {
                    test_time
                        .parse::<Timestamp>()
                        .expect(
                            "The test timestamp must be a valid RFC 3339 date and time with offset",
                        )
                        .to_zoned(TimeZone::UTC)
                } else {
                    Timestamp::now().to_zoned(TimeZone::UTC)
                };
            }
        }
    }
}
