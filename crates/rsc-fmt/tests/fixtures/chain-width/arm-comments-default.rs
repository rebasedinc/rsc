fn edit() {
    if ready {
        match part {
            DependencyType::Production => {
                toml.add_dependency(&requirement, source.as_ref(), raw)?
            }
            /* path */ /* version */,
            DependencyType::Development => {
                toml.add_dependency(&requirement, source.as_ref(), raw)?
            } // optional
            Missing => fallback, // unchanged
            _ => default,
        }
    }
}
