fn record() {
    if active {
        if enabled {
            *content =
                open_router::MessageContent::Multipart(vec![open_router::MessagePart::Text {
                    text,
                    cache_control: Some(cache_control),
                }]);
            *content = Message::new(vec![Part::Text {
                text,
                cache_control: Some(cache_control),
            }]);
        }
    }
}
