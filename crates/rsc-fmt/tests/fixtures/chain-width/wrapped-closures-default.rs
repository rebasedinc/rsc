fn convert() {
    if active {
        Ok(
            result
                .and_then(|args| dap::TcpArguments::try_from(args).map_err(|err| err.to_string())),
        )
    } else {
        Ok(result.and_then(|args| {
            dap::LongerTransportArguments::try_from(args).map_err(|err| {
                record(err);
                err.to_string()
            })
        }))
    }
}
fn context() {
    normalized.extend(x(
        values.map(|| requirements.next_if(|requirement| requirement.name == name))
    ));
}
