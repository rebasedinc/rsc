fn read() {
    let active_workspace_diagnostic_provider =
        match source.lookup(key).map_err(|error| new_error(error)) {
            Some(item) => make_value(item),
            _ => None,
        };
}
