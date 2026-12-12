fn f() {
    let output =
        Box::new(fs::File::create(f).map_err(|e| Errors::from_io(e, format!("failed to create")))?);
    let annotate_error =
        fs::File::create(f).map_err(|e| format!("failed to create {}", f.display()))?;
}
