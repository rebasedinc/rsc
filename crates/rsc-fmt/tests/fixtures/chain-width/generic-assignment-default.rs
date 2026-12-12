fn choose() {
    let func =
        instance.get_typed_func::<(), Option<Rooted<AnyRef>>>(&mut store, "return_anyref")?;
    let func = instance.get_typed_func::<(), Option<Rooted<Any>>>(&mut store, "return_anyref")?;
    let func = instance
        .get_typed_func::<(), Option<Rooted<AnyReferenceType>>>(&mut store, "return_anyref")?;
}
