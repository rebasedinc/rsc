impl History {
    fn recent(&self) {
        for event in
            events
                .iter()
                .skip(events.len().saturating_sub(max_edit_event_count_for_format(
                    &Format::CurrentEditableRegion,
                )))
        {
            consume(event);
        }
    }
}
