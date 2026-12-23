fn fetch(
    &self,
) -> &crate::generated::operations::restore_archived_snapshot::builders::RestoreArchivedSnapshotRequestBuilder
{
    self.inner()
}
fn restore(
    &self,
) -> Result<
    crate::generated::operations::restore_archived_snapshot::builders::RestoreArchivedSnapshotRequestBuilder,
    Error,
>{
    self.build()
}
