fn required() {
    if ready {
        if active {
            if idle {
                let reflect_component =
                    registration.data::<ReflectComponent>().ok_or_else(|| {
                        WorldInstanceSpawnError::UnregisteredComponent {
                            type_path: type_info.type_path().to_string(),
                        }
                    })?;
            }
        }
    }
}
