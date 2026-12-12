fn f() {
    let volumetric_view_bind_group_layout = &volumetric_lighting_pipeline
        .volumetric_view_bind_group_layouts[bind_group_layout_key.bits() as usize];
    let render_bin_entry = batch_set
        .gpu_buffers
        .render_binned_mesh_instance_buffer
        .values()[render_bin_buffer_index.0 as usize];
}
