fn register() {
    generated::components::standard::bindings::collections::local::resources::add_to_linker::<_, Ctx>(
        &mut linker,
        |ctx| ctx,
    );
    generated::components::standard::bindings::collections::local::resources::add_to_linker::<
        _,
        Ctx,
    >(&mut linker, |ctx| ctx)?;
}
