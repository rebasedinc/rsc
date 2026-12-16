fn f() {
    connection
        .outgoing_tx
        .unbounded_send(Message::Envelope(message.into_envelope(
            message_id,
            None,
            Some(sender_id.into()),
        )))?;
}
