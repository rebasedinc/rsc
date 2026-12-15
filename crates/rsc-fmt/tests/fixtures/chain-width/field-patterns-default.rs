fn state() {
    match next {
        Some(
            Descriptor::Input { .. } | Descriptor::Output { .. } | Descriptor::Diagnostic { .. },
        ) => {
            read();
        }
        _ => {}
    }
}
fn errors() {
    match result {
        Err(
            err
            @ (SettingsParseError::UnsupportedConfigurationFormat(..) | Cause::InvalidInput(..)),
        ) => {
            warn(err);
        }
        _ => {}
    }
}
fn task() {
    match item {
        Task::Run {
            status: ToolCallStatus::Pending | ToolCallStatus::InProgress | ToolCallStatus::Cancelled,
            ..
        } => {
            notify();
        }
        _ => {}
    }
}
fn framed() {
    match input {
        Some(
            snapshot @ Snapshot {
                source: SourceSelection::Current,
                ..
            },
        ) => {
            watch(snapshot);
        }
        _ => {}
    }
}
fn long() {
    match input {
        Err(
            SaveError::UnableToWriteAnUpdatedProjectConfigurationAfterResolvingWorkspacePaths {
                ..
            }
            | SaveError::Missing { .. },
        ) => {
            fail();
        }
        _ => {}
    }
}
fn record() {
    let event = Event {
        kind: match source {
            Input::Configuration { url, .. }
            | Input::Directory { url, .. }
            | Input::Repository { url, .. } => Some(url),
            _ => None,
        },
        label,
    };
}
