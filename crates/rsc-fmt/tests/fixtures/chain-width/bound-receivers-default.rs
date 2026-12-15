fn grouped() {
    let slots = (config
        .partition
        .transfer_served_cache_bytes_max
        .as_bytes_u64()
        / resident_len)
        .max(1);
    let output = invoke(&[
        "run",
        "--invoke",
        "i32_test",
        "tests/all/cli_tests/numeric_args.wat",
        "ff",
    ])?
    .output()?;
    if enabled {
        if active {
            let size = memory_tys
                .iter()
                .next()
                .map(|memory| memory.1.limits.min)
                .unwrap_or(0)
                * 64
                * 1024;
            let new_slab_slot_capacity =
                ((self.current_slot_capacity as f64 * settings.growth_factor).ceil() as u32)
                    .min((settings.max_slab_size / self.element_layout.slot_size()) as u32);
            requested_cluster_dimensions.x =
                ((requested_cluster_dimensions.x as f32 * xy_ratio).floor() as u32).max(1);
            *scroll_pos =
                (*scroll_pos + if click_pos > *scroll_pos { step } else { -step }).clamp(0., range);
            let system_data =
                &mut unsafe { &mut *context.environment.systems[system_index].get() }.system;
            let entry = &mut unsafe {
                &mut *context
                    .environment
                    .active_systems_registered_for_the_current_execution_interval[system_index]
                    .get()
            }
            .system;
        }
    }
}
