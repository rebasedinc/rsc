async fn read() {
    let contents = storage::checked::from_bytes::<FileHeader>(
        buffer.as_slice().get(..size_of::<FileHeader>())?,
    );
    let limits = Limits::from_specifications(
        storage::read_constraints(build_constraints, &client_builder).await?,
    );
}
