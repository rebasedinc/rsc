fn collect() {
    gather(once(first_workflow).chain(elements.iter().map(|v| match v {
        Some(item) => item.convert(),
        None => empty(),
    })));
    gather(
        once(first_workflows).chain(elements.iter().map(|v| match v {
            Some(item) => item.convert(),
            None => empty(),
        })),
    );
    collect_results(
        once(validate(&record.primary_configuration_for_updates)).chain(record.items.iter().map(
            |item| match item {
                Action::Forward(message) | Action::Retry(message) => {
                    validate_message_payload(message)
                }
                Action::Skip => done(),
            },
        )),
    )
}
fn layers() {
    render(once(initial_validation_result).chain(convert_message_layer(
        current_session,
        active_document,
        previous_configuration,
    )));
    render(
        once(initial_validation_result).chain(convert_message_layers(
            current_session,
            active_document,
            previous_configuration,
        )),
    );
}
fn decode() {
    if let Ok(value) = storage::decode_record::<application::DataRecord>(&extract_json_payload_at(
        &event.message_with_metadata,
    )) {
        return value;
    }
    if let Ok(value) = storage::decode_record::<application::DataRecord>(
        &extract_json_payload_from(&event.message_with_metadata),
    ) {
        return value;
    }
    if let Ok(value) = storage::decode_record::<application::DataRecord>(
        &mut extract_json_payload_at(&event.message_with_metadata),
    ) {
        return value;
    }
}
