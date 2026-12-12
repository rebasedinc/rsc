fn f() {
    let output =
        fs::File::create(f).map_err(|e| Errors::from_io(e, format!("failed to create")))?;
}
