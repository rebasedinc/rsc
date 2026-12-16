fn f() {
    if ready {
        if cond {
            if ready {
                if cond {
                    if ready {
                        if cond {
                            if ready {
                                if cond {
                                    return Err(BackendError::BackendAccess(
                                        wasmtime::format_err!("Input index out of range: {idx}"),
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
