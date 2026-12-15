fn tags() {
    let &[
        Tag::Position(position),
        Tag::CallSite(caller_location),
        Tag::Frame(saved_stack_pointer),
    ] = frame
    else {
        return;
    };
}
fn events() {
    let [
        Event::Update {
            counter,
            transaction,
            revision,
            target,
            group,
            suffix,
        },
    ] = events
    else {
        return;
    };
}
fn pairs() {
    while let Some(
        [
            (Mass(first), first_position, first_speed),
            (Mass(second), second_position, second_speed),
        ],
    ) = pairs.next()
    {
        advance();
    }
}
