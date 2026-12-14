fn packages() {
    Ok(
        dependencies.filter(DependencyDirection::Reverse, |package| {
            package.in_workspace() || is_fork(package.source())
        }),
    )
}
