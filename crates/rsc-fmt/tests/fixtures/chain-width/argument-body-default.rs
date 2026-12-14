fn registers() {
    self.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa(thread_id, path, remote_connection, |_| {
        true
    });
    self.path_is_referenced_by_unarchived_threads_matching(
        thread_id,
        path,
        remote_connection,
        |_| true,
    );
}
