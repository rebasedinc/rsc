fn register() {
    linker
        .root()
        .func_wrap("f", |_, _: ()| -> Result<ComponentRegistrationResult> {
            Ok(())
        })?;
}
