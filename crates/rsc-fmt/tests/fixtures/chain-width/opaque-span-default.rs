fn trace() {
    let span =
        trace::begin_span!("update_system", components = ?access_components.0, count = query.iter().len())
            .entered();
}
