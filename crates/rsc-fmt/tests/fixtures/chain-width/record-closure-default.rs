fn f() {
    let invalid_variant =
        |expected, actual| AccessErrorKind::IncompatibleEnumVariantTypes { expected, actual };
}
