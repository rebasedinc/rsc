fn message() {
    return "No input latency samples recorded yet. Try typing or clicking inside the selected text buffer first."
        .to_string();
}
fn fail() {
    return Err(Error::Invalid(
        "success_status_codes must not be empty — would cause retry storms against healthy endpoints"
            .to_string(),
    ));
}
