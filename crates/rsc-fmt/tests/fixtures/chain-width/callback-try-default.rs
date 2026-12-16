fn f() {
    if ready {
        for item in items {
            if item.enabled() {
                let pyproject_toml = PyProjectToml::from_string(contents, &pyproject_path)
                    .map_err(|err| {
                        WorkspaceErrorKind::Toml(pyproject_path.clone(), Box::new(err))
                    })?;
            }
        }
    }
}
