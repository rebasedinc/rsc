fn f() {
    warn!(
        stream_id,
        topic_id,
        partition_id,
        ?kind,
        count,
        limit = config.partition.consumer_offsets_max,
        "recovered consumer offsets exceed"
    );
    warn!(
        ?error,
        "server HTTP: undecodable send_messages commit confirmation for the partition"
    );
    warn!(stream_id, %kind, limit = config.partition.consumer_offsets_max, "recovered consumer offsets exceed the admission");
    debug!(?self.kind, other = &value, "recovered consumer offsets exceed the configured admission limit");
}
