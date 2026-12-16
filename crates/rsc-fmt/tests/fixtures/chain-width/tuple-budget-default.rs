fn make() {
    call(&Bindings::sequential((
        &textures.blend_texture.default_view,
        &sampler,
    )));
}
fn convert() {
    Ok(Some((
        compiler,
        child_stdin,
        child_stdout,
        process_status,
        task,
    )))
}
fn nested() {
    output(
        first,
        second,
        &BindGroupEntries::sequential((
            &view_a.texture_view,
            &view_b.texture_view,
            &uniform_buffer,
        )),
        more,
    );
}
