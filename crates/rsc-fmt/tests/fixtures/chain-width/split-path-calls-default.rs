fn color() {
    if ready {
        match color {
            Color::Srgba(color) => Ok(color),
            _ => Err(AnimationEvaluationError::PropertyNotPresent(decode::<
                TextColor,
            >(
                value
            ))),
        }
    }
}
fn after() {
    if active {
        deps.iter().position(|dep| {
            normalized_dependency_specifiers(&dep.to_lowercase())
                > normalized_dependency_specifiers(&required_dependency_string.to_lowercase())
        })
    }
}
