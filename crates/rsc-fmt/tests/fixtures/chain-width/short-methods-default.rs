fn combine() {
    marker = marker.or(UniversalMarker::new(
        MarkerTree::TRUE,
        ConflictMarker::from_conflict_item(item),
    )
    .combined());
    marker = marker.and(
        UniversalMarker::new(MarkerTree::TRUE, ConflictMarker::from_conflict_item(item)).combined(),
    );
    if active {
        if active {
            marker =
                marker.or(
                    UniversalMarker::new(MarkerTree::TRUE, marker_from(selected_extras)).combined(),
                );
            marker = marker.or(UniversalMarker::new(
                MarkerTree::TRUE,
                marker_from(selected_entries),
            )
            .combined());
        }
    }
}
