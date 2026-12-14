fn save() {
    let dir = self.consumer_group_offsets_location.as_deref().ok_or(
        PartitionInstallError::NoOffsetDir {
            partition_id: self.partition_id.clone(),
        },
    )?;
    self.settings.push(&Row { enabled });
}
