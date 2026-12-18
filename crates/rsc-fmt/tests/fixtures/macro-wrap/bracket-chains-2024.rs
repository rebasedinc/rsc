fn f() {
    let short = v![Message::builder()
        .channel(channel)
        .payload(payload)
        .send(true)
        .finish()?];
    let mut messages = list![
        IggyMessage::builder()
            .payload(names::MESSAGE_PAYLOAD.into())
            .build()?,
    ];
    let call = batch!(
        Message::builder()
            .channel(channel)
            .payload(payload)
            .send(true)
            .finish()?
    );
    let array = [Message::builder()
        .channel(channel)
        .payload(payload)
        .send(true)
        .finish()?];
}
