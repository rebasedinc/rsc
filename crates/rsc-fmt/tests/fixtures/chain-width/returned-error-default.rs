fn read() {
    return Some(Err(io_handler::Error::new(error)
        .context(format!("failed to read directory entry in {path:?}"))));
}
