fn read() {
    if ready {
        let mut reader = IntoSystem::into_system(
            |mut events: MessageReader<TestEvent>| -> Option<TestEvent> {
                events.read().last().copied()
            },
        );
    }
}
fn short() {
    let callback = IntoSystem::into_system(
        |mut events: MessageReader<TestEvent>| -> Option<TestEvent> { None },
    );
}
