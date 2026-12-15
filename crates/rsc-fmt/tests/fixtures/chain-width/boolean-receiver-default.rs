fn select() {
    if enabled {
        let missing_optional_dependency =
            !dependency.optional_dependencies.contains_key(alternative)
                && !externally_selected_alternative;
        let missing = !dependency.optional_dependencies.contains_key(alternative)
            && !externally_selected_alternative;
        let required = !dependency.contains_key(alternative) && !externally_selected_alternative;
    }
}
