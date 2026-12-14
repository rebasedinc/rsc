fn send() {
    Some(
        encode(Record {
            row: Row {
                name,
                data,
                value,
                status,
            },
            enabled: true,
        })
        .expect("valid"),
    );
    Arc::new(
        Language::new(
            Config {
                name,
                matcher: Matcher {
                    paths,
                    flags,
                    rules,
                    options,
                },
            },
            grammar,
        )
        .with_variables(query)
        .unwrap(),
    );
    Some(encode(id).expect("valid"));
}
