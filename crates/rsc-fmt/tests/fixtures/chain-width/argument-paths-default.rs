fn open() {
    Ok(crate::generated::operations::restore_archived_snapshot::builders::RestoreArchivedSnapshotRequestBuilder(
        payload,
    )?)
}
fn read() {
    let result = parse(first, second, third).map_err(
        crate::generated::operations::restore_archived_snapshot::builders::RestoreArchivedSnapshotRequestBuilder,
    )?;
}
