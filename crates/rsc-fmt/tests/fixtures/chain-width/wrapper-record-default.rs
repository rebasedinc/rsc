fn failure() {
    return Err(
        identity.refusal(PartitionRecoveryRefusal::StorageSizeMismatch {
            start_offset,
            on_disk_bytes: raw_messages_size,
            expected_bytes: messages_size,
        }),
    );
}
