fn prepare() {
    let multiscattering_lookup_texture =
        pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some("scatter"),
            ..default()
        });
    let mut resize_command_encoder =
        render_device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("copy_buffer_on_resize"),
        });
    let mut compute_render_pass =
        render_context
            .command_encoder()
            .begin_compute_pass(&ComputePassDescriptor {
                label: Some("GPU readback compute pass"),
                ..default()
            });
    commands
        .entity(root_entity)
        .try_insert(Propagate(ComputedUiRenderTargetInfo {
            camera: target.camera(),
            ..default()
        }));
    let texture = device.create(
        queue,
        &TextureDescriptor {
            label: Some("image"),
            usage: Usage::COPY_DST | Usage::BINDING,
        },
        order,
    );
}
