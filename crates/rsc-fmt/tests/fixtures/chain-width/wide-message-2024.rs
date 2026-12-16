fn fail() {
    if ready {
        if active {
            if open {
                if has_content {
                    if has_error {
                        return Err(::transport::event_stream::error::Error::invalid_frame(
                            format!(
                                "The connection closed before the client received the complete response body."
                            ),
                        ));
                    }
                }
            }
        }
    }
}
