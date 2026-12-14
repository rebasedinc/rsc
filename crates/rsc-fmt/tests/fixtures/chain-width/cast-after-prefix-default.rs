fn lookup() {
    let value = *entries
        .get(&index)
        .expect("the entry must exist before the renderer starts the next stage")
        as _;
    let value = *entries
        .get(&index)
        .expect("the entry must exist before the renderer starts the next job")
        as _;
}
