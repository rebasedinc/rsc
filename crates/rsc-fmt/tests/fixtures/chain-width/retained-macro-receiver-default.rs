fn read() {
    if nested {
        if nested {
            if nested {
                if nested {
                    if nested {
                        if nested {
                            if nested {
                                if nested {
                                    if nested {
                                        if nested {
                                            if nested {
                                                return Err(Error::JsonError(
                                                    format!(
                                                        "error parsing `accessToken`: {code} - {message}"
                                                    )
                                                    .into(),
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
