fn collect() {
    let filtered = params
        .iter()
        .filter(|p| matches!(p, Parameter::Matrix { .. }))
        .collect();
    stale
        .child("cached.bin")
        .write_binary(&vec![42; 1024 * 1024])?;
    let tokens = field
        .attrs
        .remote
        .as_ref()
        .map(|ty| quote!(<#ty as ReflectRemote>::method()));
}
fn build() {
    types.ty().function(
        vec![ValType::I32; func.params],
        vec![ValType::I32; func.results],
    );
    let current_keys: HashSet<String> =
        input.keys.iter().filter_map(|key| key.id.clone()).collect();
    let collected_parameter_references: Vec<&dyn AsRef<str>> =
        params.iter().map(|p| p.as_ref() as &_).collect();
}
fn insert() {
    atlas
        .get_or_insert_with(key, &mut || {
            Ok(Some((size, Cow::Owned(vec![0u8; byte_count]))))
        })
        .expect("allocation should succeed")
        .expect("callback returns Some");
}
