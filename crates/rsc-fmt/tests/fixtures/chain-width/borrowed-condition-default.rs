fn split() {
    let (reasoning_opaque, reasoning_text, reasoning_source) =
        if let Some(details) = &message.reasoning_details {
            (details.opaque, details.text, details.source)
        } else {
            (None, None, None)
        };
}
