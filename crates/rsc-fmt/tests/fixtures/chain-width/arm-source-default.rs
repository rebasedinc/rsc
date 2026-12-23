fn decode() {
    Err(match code {
        "invalid" => {
            crate::operation::get_certificate::GetCertificateError::RegionalSignerUnavailableException(
                {
                    let result = parse(request);
                    result
                },
            )
        }
        _ => other,
    })
}
