fn collect() {
    events.filter_map(|event| {
        let fields = event.fields();
        match fields {
            (
                Some(user_id),
                Some(device_id),
                Some(time),
                Some(message),
                Some(sequence),
                Some(location),
            ) => Some(assemble_notification(
                user_id, device_id, time, message, sequence, location,
            )),
            _ => None,
        }
    })
}
