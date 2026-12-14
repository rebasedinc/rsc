fn check() {
    let range = range.clone().intersection(&Range::singleton(
        candidate.version().clone().as_normalized(),
    ));
    let range = range.clone().intersection(&Range::singleton(version));
}
