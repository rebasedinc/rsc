fn collect() {
    first
        .iter()
        .filter(|item| !item.is_empty())
        .chain(
            pending_render_entries
                .iter()
                .filter_map(|(entity, main_entity)| {
                    if short.entity_pair_is_visible(*entity, *main_entity) {
                        Some((entity, main_entity))
                    } else {
                        None
                    }
                }),
        )
}
