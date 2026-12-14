fn register() {
    world
        .commands()
        .queue(|_world: &mut WorldState| -> () { todo!() });
    linker
        .root()
        .func_wrap("f", |_, _: ()| -> Result<()> { Ok(()) })?;
    world.commands().queue(|_world: &mut Env| -> () { todo!() });
}
