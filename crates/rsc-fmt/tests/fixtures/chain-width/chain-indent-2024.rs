fn read() {
    return Err(Error::LastOperationFailed(format_err!(
        self.context
            .as_body_size_error(maximum_requested_body_length)
    )));
}
