fn decode() {
    take(
        &mut crate::messages::deserialize::decode_configured_message::<Header>(
            payload,
            options,
            resource_limits,
            context,
            message_offset,
            previous_message,
        ),
    );
    take(
        &crate::messages::deserialize::decode_complete_document_or_report(Options {
            mode,
            options,
            context,
            maximum_depth,
        }),
    );
}
