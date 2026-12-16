fn convert() {
    let option_string_to_tuple_out = instance
        .get_typed_func::<(Option<&str>,), ((u32, WasmStr),)>(
            &mut store,
            "option-string-to-tuple",
        )?;
    let option_str_to_tuple = instance.get_typed_func::<(Option<&str>,), ((u32, WasmStr),)>(
        &mut store,
        "option-string-to-tuple",
    )?;
}
