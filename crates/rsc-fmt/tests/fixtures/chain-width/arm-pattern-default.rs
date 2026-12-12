fn f() {
    match value {
        ParseErrorKind::Custom(StyleParseErrorKind::VeryLongMediaQueryExpectedFeatureNameHere(
            ..,
        )) => {}
        _ => {}
    }
}
