fn build() {
    if ready {
        sink.push_command(source.clone().replace_default_element(
            "use the default entry until the next configuration refresh.",
        ));
        sink.push_command(
            source.clone().replace_default_element(
                simple::<i32>.into_function().with_overload(simple::<i64>),
            ),
        );
        if enabled {
            sink.push_command(source.clone().replace_default_element(
                simple::<i32>.into_function().with_overload(simple::<i64>),
            ));
        }
    }
}
fn bind() {
    if ready {
        let bound =
            wrap(source.clone().replace_default_element(
                simple::<i32>.into_function().with_overload(simple::<i64>),
            ));
    }
}
fn choose() {
    if ready {
        if enabled {
            let bound = wrap(
                source
                    .clone()
                    .replace_default_element(first_argument_descriptor, second_argument_descriptor),
            );
        }
    }
}
fn render() {
    func.with_overload(
        renderer.chain(
            renderer.chain(
                renderer.chain(renderer.chain(renderer.chain(simple::<i128>.into_function()))),
            ),
        ),
    );
    sink.push_command(
        encoder.prepare(
            renderer.apply(
                scene
                    .assets()
                    .iter()
                    .filter_map(resolve_resource_for_current_view)
                    .collect(),
            ),
        ),
    );
}
fn install() {
    cache
        .entries()
        .register_asset_handle(asset.id(), asset.name(), current_asset_configuration)?;
    cache.entries().register_asset_handle(
        asset.id(),
        asset.name(),
        previous_asset_configuration,
    )?;
    cache.entries().register_asset_handle(
        asset.id(),
        asset.name(),
        current_asset_configuration,
    )??;
    record(
        cache
            .entries()
            .register_asset_handle(asset.id(), asset.name(), asset_configuration)?,
    );
    let result =
        cache
            .entries()
            .register_asset_handle(asset.id(), asset.name(), asset_configuration)?;
}
fn write() {
    if active {
        let Some(mut first_available_uploaded_gpu_resource_writer) = contact_shadows_buffer
            .0
            .get_writer(views.iter().len(), &render_device, &render_queue)
        else {
            return;
        };
    }
}
