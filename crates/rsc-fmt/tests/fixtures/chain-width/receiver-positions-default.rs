fn send() {
    if ready {
        if open {
            let reply =
                dest.extend_from_slice(previously_buffered_bytes_from_the_pending_request_payload)?;
            store.extend_from_slice(
                previously_buffered_bytes_from_the_pending_request_payload_data,
            )?;
            return dest
                .extend_from_slice(previously_buffered_bytes_from_the_pending_request_payload);
        }
    }
}
fn update() {
    if ready {
        match part {
            Some(value) => dest
                .extend_from_slice(previously_buffered_bytes_from_the_pending_request_payload_data),
            None => {
                dest.extend_from_slice(previously_buffered_bytes_from_the_pending_request_payload)?
            }
        }
    }
}
