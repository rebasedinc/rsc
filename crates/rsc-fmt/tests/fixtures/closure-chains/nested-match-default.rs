fn collect() {
    out.extend(elements.content.iter().filter_map(|content| match content {
        Some(a) => a.to_record(),
        None => None,
    }));
    out.extend(
        documents
            .content
            .iter()
            .filter_map(|content| match content {
                Some(a) => a.to_record(),
                None => None,
            }),
    );
    out.extend(
        documents
            .content
            .iter()
            .filter_map(|content| match content {
                Some(a) => a.to_record(),
                None => None,
            }),
    );
    one(documents
        .content
        .iter()
        .filter_map(|content| match content {
            Some(a) => a.to_record(),
            None => None,
        }));
    collection_with_a_long_label.extend(documents.content.iter().filter_map(
        |content| match content {
            Some(a) => a.to_record(),
            None => None,
        },
    ));
    collection_with_a_long_label.extend(documents.content.iter().filter_map(|content| {
        match content.view {
            Some(a) => a.to_record(),
            None => None,
        }
    }));
    events.extend(state.tool_calls_by_index.drain().map(|(_, tool_call)| {
        match parse(&tool_call) {
            Ok(input) => Some(input),
            Err(_) => None,
        }
    }));
}
fn render() {
    current_window_events.extend(queue.items_by_stream.drain().filter_map(|(key, event)| {
        match decode_with_rules_for_current_frame(&event.message_with_original_source_and_context) {
            Ok(input) => Some(input),
            Err(_) => None,
        }
    }));
    active_document_messages_for_window.extend(queue.items_by_stream.drain().filter_map(
        |(key, event)| match decode_with_rules_for_current_frame(
            &event.message_with_original_source_and_context,
        ) {
            Ok(input) => Some(input),
            Err(_) => None,
        },
    ));
}
fn convert() {
    find_input(ctx, spec, Opcode::Read).and_then(|shift| {
        match lookup_value(
            ctx,
            Input {
                node: shift,
                index: 1,
            },
        ) {
            Some(value) if value <= 3 => Some((
                Input {
                    node: shift,
                    index: 0,
                },
                value as u8,
            )),
            _ => None,
        }
    })
}
fn preserve_block() {
    active_document_messages_for_window.extend(queue.items_by_stream.drain().filter_map(
        |(key, event)| {
            match decode_with_rules_for_the_current_frame_using_the_document_configuration_and_available_resources(
                &event.message,
            ) {
                Ok(input) => Some(input),
                Err(_) => None,
            }
        },
    ));
}
