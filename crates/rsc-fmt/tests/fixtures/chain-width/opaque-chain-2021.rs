fn read() {
    return Err(StreamError::LastOperationFailed(format_err!(self
        .context
        .as_body_size_error(total))));
}
