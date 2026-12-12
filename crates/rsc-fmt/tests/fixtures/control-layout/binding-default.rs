fn check() {
    let dependents_waiting_on_rec_load =
        if rec_dep_load_state.is_loaded() || rec_dep_load_state.is_failed() {
            Some(value)
        } else {
            None
        };
    let (loader_index, is_new) =
        if let Some(index) = self.type_path_to_preregistered_loader.remove(type_path) {
            (index, false)
        } else {
            (fallback(), true)
        };
    let compute_module_with_a_very_long_name =
        match shader_cache.get(id, descriptor.shader.id(), &descriptor.shader_defs) {
            Some(module) => module,
            None => fallback(),
        };
    let compute_module_with_a_very_long_name = if registry
        .all_matching_objects_with_this_name(key)
        .contains(&candidate_id)
    {
        check_item();
        yes
    } else {
        no
    };
    let label = if left && right { yes } else { no };
}
