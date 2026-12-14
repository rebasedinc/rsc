fn group() {
    if let Some(project) = selected {
        let additions: FxHashMap<&PackageName, BTreeSet<ShortSpecifier>> = changelog
            .installed
            .iter()
            .fold(HashMap::new(), |mut items, version| {
                items.insert(version);
                items
            });
    }
}
fn lookup() {
    if let Some(pointer_state) = state {
        if hovered {
            if active {
                let mut entities_to_send_leave =
                    pointer_state.get_ancestors(&hovered_entity).map_or_else(
                        || {
                            warn();
                            Some(true)
                        },
                        |row| {
                            row.run();
                            row
                        },
                    );
            }
        }
    }
}
