fn handle(value: State) {
    match value {
        State::BorrowError => {
            panic!("cannot enter a task-local scope while the task-local storage is borrowed")
        }
        State::AccessError => {
            panic!("cannot enter a task-local scope while the underlying thread-local is destroyed")
        }
        State::Closed => panic!("the task ended"),
    }
}
