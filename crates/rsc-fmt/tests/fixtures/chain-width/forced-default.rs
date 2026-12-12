fn f() {
    let a = Outer(
        materials.add(Record {
            field: Nested {
                long_field: 1,
                second_field: 2,
            }
            .into(),
        }),
    );
    let b = Ok(materials.add(Record {
        field: Nested {
            long_field: 1,
            second_field: 2,
        }
        .into(),
    }));
}
