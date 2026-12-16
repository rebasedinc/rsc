fn measure() {
    if ready {
        if ready {
            names.values(&name_map(map, |i| Ok(reencoder.component_value_index(i)))?);
            names.values(&name_map(map, |i| Ok(reencoder.component_module_index(i)))?);
            names.values(&name_map(
                map,
                |i| Ok(reencoder.component_library_index(i)),
            )?);
            names.values(&name_map(map, |i| {
                Ok(reencoder.component_instance_index(i))
            })?);
        }
    }
}
