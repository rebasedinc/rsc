fn merge() {
    if let Some(value) = current {
        for parent_extra in extras {
            for candidate in items.filter(|item| item.is_compatible_with(parent_extra)) {
                competing_marker =
                    competing_marker
                        .or(DependencyContext::Extra(parent_extra)
                            .requirement_marker(candidate.marker));
                competing_marker = competing_marker
                    .or(DependencyContext::Extra(extra_label).requirement_marker(candidate.marker));
                competing_marker = competing_marker
                    .or(DependencyContext::Extra(original_extra_key)
                        .requirement_marker(candidate.marker));
                competing_marker = competing_marker.and(
                    DependencyContext::Extra(parent_extra).requirement_marker(candidate.marker),
                );
            }
        }
    }
}
fn update() {
    if let Some(entry) = entry {
        for item in list {
            for user in users {
                if let Some(rule) = user.rule() {
                    if let Some(key) = rule.key() {
                        competing_marker = competing_marker
                            .or(DependencyContext::Extra(parent_extra)
                                .requirement_marker(candidate.marker));
                        competing_marker = competing_marker
                            .or(DependencyContext::Extra(key).requirement_marker(candidate.marker));
                    }
                }
            }
        }
    }
}
