fn resource(i: &mut Table) {
    i.resource("resource", ResourceType::host::<Resource2>(), |_, _| Ok(()))?;
    i.resource(
        "resource2",
        ResourceType::host::<Resource2>(),
        |_, _| Ok(()),
    )?;
    i.resource("resource12", ResourceType::host::<Resource2>(), |_, _| {
        Ok(())
    })?;
    i.resource("resource2", ResourceType::host::<Resource2>(), |_, _| {
        Ok(id)
    })?;
    i.resource(
        "resource2",
        ResourceType::host::<Resource2>(),
        |_, _| Ok({}),
    )?;
}
