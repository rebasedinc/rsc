fn select() {
    diff.read(cx).snapshot(cx).hunks_intersecting_range(
        Anchor::min_for_buffer(buffer.remote_id())..Anchor::max_for_buffer(buffer.remote_id()),
        buffer,
    );
    let value = trim_metadata_range(
        source,
        content_range.start + delimiter + 1..content_range.end - delimiter,
    );
    self.edits_since_in_range(
        since,
        Anchor::min_for_buffer(self.remote_id)..Anchor::max_for_buffer(self.remote_id),
    );
}
fn apply() {
    if ready {
        if active {
            for event in
                snapshot.hunks_intersecting_range(Anchor::MIN..Anchor::MAX, &buffer_snapshot)
            {
                work();
            }
        }
    }
}
