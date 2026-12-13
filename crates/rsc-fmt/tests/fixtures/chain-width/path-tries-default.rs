fn apply() {
    Ok(registry::operations::prepare_target_workspace_dependencies(
        a, b, c,
    )?);
    Ok(registry::operations::prepare_target_workspace_dependencies(
        a, b, c,
    ));
}
