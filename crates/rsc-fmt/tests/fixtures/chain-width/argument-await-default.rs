async fn error() {
    if a {
        if b {
            if c {
                Err(Error::PermanentState(
                    describe_failure("load", status, &self.resource_label, response).await,
                ))
            }
        }
    }
}
