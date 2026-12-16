fn decode() {
    Err(match code {
        "invalid" => {
            crate::operation::issue_certificate::IssueCertificateError::MalformedCertificateRequest(
                {
                    let result = parse(request);
                    result
                },
            )
        }
        _ => other,
    })
}
