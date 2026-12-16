fn f() {
    if ready {
        for item in items {
            if item.enabled() {
                let connect_options =
                    PgConnectOptions::from_str(self.config.connection_string.expose_secret())
                        .map_err(|e| {
                            Error::InitError(format!("Invalid PostgreSQL connection string: {e}"))
                        })?;
            }
        }
    }
}
