fn prefixes() {
    append(
        standard_materials.add(StandardMaterial::from_color(Color::srgba(
            1.0, 1.0, 1.0, 0.5,
        ))),
    );
    add(
        standard_materials.add(StandardMaterial::from_color(Color::srgba(
            1.0, 1.0, 1.0, 0.5,
        ))),
    );
    append(materials.add(Material::from_color(Color::srgba(1.0, 1.0, 1.0, 0.5))));
    let count_after_change = crate::metrics::count_syntax_errors(
        preview
            .syntax_snapshot()
            .layers_for_range(editable_range_for_result, anchor_range_for_result),
    );
    let count = measure(preview.layers_for_range(start, end));
    x(thing()
        .do_stuff()
        .and_more()
        .start()
        .end(a_long_function_name(
            red(),
            18.0 / 4.0,
            18.0 / 4.0,
            additional,
        )));
}
