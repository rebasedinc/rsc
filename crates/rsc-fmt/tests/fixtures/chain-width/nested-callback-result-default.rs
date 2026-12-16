fn layout() {
    Box::new(
        move |any_entity: AnyEntity, window: &mut Option<&mut Window>, cx: &mut App| {
            any_entity
                .downcast::<T>()
                .unwrap()
                .update(cx, |entity_state, cx| {
                    on_new(entity_state, window.as_deref_mut(), cx)
                })
        },
    );
}
fn test() {
    let dwarf_package = compilation
        .dwarf_package_bytes
        .map(
            |bytes| -> Option<DwarfPackage<gimli::EndianSlice<'_, gimli::LittleEndian>>> {
                read_dwarf_package_from_bytes(bytes, &buffer, compilation.tunables)
            },
        )
        .flatten();
}
