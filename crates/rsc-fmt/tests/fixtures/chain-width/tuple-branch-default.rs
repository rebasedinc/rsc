fn f() {
    bind_group_layout_entries.extend_from_slice(&BindGroupLayoutEntries::with_indices(
        ShaderStages::FRAGMENT,
        ((
            1,
            if flags.contains(VolumetricFogBindGroupLayoutKey::MULTISAMPLED) {
                texture_depth_2d_multisampled()
            } else {
                texture_depth_2d()
            },
        ),),
    ));
}
