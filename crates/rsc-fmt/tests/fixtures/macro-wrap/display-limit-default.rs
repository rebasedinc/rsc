fn f() {
    assert!(!h::exists(&start, Path::new("test/unicode-bogus-path-xー")));
    assert!(!h::exists(
        &start,
        Path::new("test/unicode-bogus-path-xxー")
    ));
    assert!(!h::exists(
        &start,
        Path::new("test/unicode-bogus-path-xx丁")
    ));
    assert!(!h::exists(&start, Path::new("test/unicode-bogus-path-xxx")));
    assert_eq!(Markdown::escape("العربيّة [link]"), r"العربيّة \[link\]");
}
