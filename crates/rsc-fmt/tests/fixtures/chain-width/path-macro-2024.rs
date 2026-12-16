fn select() {
    let id = output.add(get_string!(
        path.parent()
            .context("missing path")?
            .to_str()
            .context("invalid directory encoding")?
    ));
}
