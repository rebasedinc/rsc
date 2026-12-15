fn visible() {
    if x {
        (if reset {
            Either::Left(visible.iter())
        } else {
            Either::Right(
                other
                    .added_entities()
                    .iter()
                    .map(|entity| fetch(entity))
                    .filter_map(|entity| find(entity)),
            )
        })
        .chain(last_frame_view_pending_queues.iter().filter_map(
            |(entity, main_entity)| {
                if render_view_visible_mesh_entities.entity_pair_is_visible(*entity, *main_entity) {
                    Some((entity, main_entity))
                } else {
                    None
                }
            },
        ))
    }
}
