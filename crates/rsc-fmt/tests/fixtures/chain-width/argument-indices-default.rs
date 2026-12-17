fn packets() {
    read(&packet[HEADER_BYTES..HEADER_BYTES + fixed_header_length + current_record_payload_length]);
    read(
        &packets[HEADER_BYTES..=HEADER_BYTES + fixed_header_length + current_record_payload_length],
    );
    read(
        &packets
            [HEADER_BYTES..=HEADER_BYTES + fixed_header_length + current_record_payload_lengths],
    );
    read(
        &packets[first
            ..current_record_payload_length_in_bytes_after_removing_the_enclosing_message_header_and_checksums],
    );
}
fn copy() {
    if available {
        if ready {
            block[..size]
                .copy_from_slice(&self.buffer[self.buffer_position..self.buffer_position + size]);
        }
    }
    self.next_frame.entries.replay(
        &self.rendered_frame.entries.insertion_history
            [range.start.entry_handle_index..range.end.entry_handle_index],
    );
}
fn upload() {
    if available {
        if ready {
            if let Some(stream) = writer {
                return match OutputStream::write(
                    &mut **stream,
                    MessageBytes::copy_from_slice(&buffer[..size]),
                ) {
                    Ok(count) => sent(count),
                    Err(err) => failed(err),
                };
            }
        }
    }
}
