fn collect() {
    data.map(|input| {
        let (
            inputs,
            edited_buffer,
            edited_buffer_snapshot,
            edits,
            cursor_position,
            editable_range_in_buffer,
        ) = input;
        act();
    });
}
fn load() {
    if let Some(EditPipelineEntry::StreamingNewText {
        streaming_diff,
        edit_cursor,
        reindenter,
        original_snapshot,
        ..
    }) = current_edit
    {
        work();
    }
}
fn receive() {
    let Frame::Lifecycle(PartitionRead {
        namespace: requested_namespace,
        read: Poll {
            consumer: requested_consumer,
            args,
        },
        reply,
    }) = inbox.pop()
    else {
        return;
    };
}
fn bounds() {
    let BorderRect {
        min_inset: Vec2 { x: left, y: top },
        max_inset: Vec2 {
            x: right,
            y: bottom,
        },
    } = border;
}
fn decode() {
    match state {
        Err(RecoveryError::Snapshot(SnapshotError::UnsupportedFormatVersion {
            found,
            expected,
        })) => {
            verify();
        }
        _ => {}
    }
}
fn check() {
    match token {
        Err(
            LockParseError::UnsupportedVersion { supported, version }
            | LockParseError::UnparsableVersion {
                supported, version, ..
            },
        ) => {
            warn();
        }
        _ => {}
    }
}
