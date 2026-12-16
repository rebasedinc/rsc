fn check() {
    assert!(
        Rotation {
            sin: 10.0,
            cos: 5.0,
        }
        .try_normalize()
        .is_some()
    );
}
