fn check_limits() {
    if !*max_pending_changes_warning_emitted
        && pending_requests
            .iter()
            .any(|request| request.configuration.constraints.len() > MAX_CONSTRAINTS_PER_REQUEST)
    {
        warn!();
    }
    match selection {
        Err(SelectionError::MissingTarget(request))
            if request.platform().is_some_and(Platform::is_unix)
                && request.target().is_some_and(|target| {
                    target.version() == MAXIMUM_SUPPORTED_VERSION_FOR_THE_SELECTED_PLATFORM
                }) =>
        {
            return Err(error);
        }
        _ => {}
    }
}
