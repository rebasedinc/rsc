fn merge() {
    let (lower, upper, others) = specifiers.into_iter().fold(
        (None, None, Vec::new()),
        |(lower, upper, mut rest), spec| match *spec.operator() {
            Above => raise(lower),
            Below => reduce(upper),
            Other => keep(rest),
        },
    );
    let (lower, upper, others) = specifiers.into_iter().fold(
        (None, None, Vec::new()),
        |(lower, upper, mut rest), spec| match *spec.operator() {
            Above => raise(lower),
            Below => reduce(upper),
            Other => keep(rest),
        },
    );
}
fn fits() {
    source
        .iter()
        .fold(initial_accumulator_val, |value, item| match get_value(id) {
            A => begin(),
            B => done(),
        });
}
fn needs_block() {
    source.iter().fold(initial_accumulator_vals, |value, item| {
        match get_value(id) {
            A => begin(),
            B => done(),
        }
    });
}
fn borrowed() {
    select(id, |value, item| {
        match &settings_store.default_settings.provider {
            A => begin(),
            B => done(),
        }
    });
}
