fn convert() {
    queue.push(wrap(
        read_index_from_the_current_workspace_transaction(item) as i32,
    ));
    self.0
        .find(oid.as_ptr().to_void())
        .map(|value| Outer(BorrowedObjectIdentifierHandle::wrap(*value as *mut _)))
}
