fn bindings() {
    if ready {
        commands
            .entity(view_entity)
            .insert(ViewDownsampleDepthBindGroup(
                view_depth_pyramid.create_bind_group(
                    &render_device,
                    if is_multisampled {
                        "downsample multisample depth bind group"
                    } else {
                        "downsample depth bind group"
                    },
                    &pipeline_cache.get_bind_group_layout(if active {
                        &pipeline.first
                    } else {
                        &pipeline.second
                    }),
                    &sampler,
                ),
            ));
        commands
            .entity(view_entity)
            .insert(Group(view_depth_pyramid.create_bind_group(
                &render_device,
                if is_multisampled {
                    "downsample multisample depth bind group"
                } else {
                    "downsample depth bind group"
                },
                &pipeline_cache.get_bind_group_layout(if active {
                    &pipeline.first
                } else {
                    &pipeline.second
                }),
                &sampler,
            )));
    }
}
fn returns() {
    if ok {
        if ready {
            Ok(
                receiver.convert_result(ArgumentSignature::from(Argument::from_sub_result(
                    source, rest,
                ))),
            );
            return Err(receiver.convert_result(ArgumentSignature::from(
                Argument::from_sub_result(source, rest),
            )));
        }
    }
}
