fn log() {
    panic!(
        "Transmuted state for {} attempts to access terms that are not allowed by original state {}.",
        DebugName::type_name::<(NewD, NewF)>(),
        DebugName::type_name::<(D, F)>()
    );
}
fn one() {
    panic!(
        "An unexpected value was found for the following generic type: {}",
        DebugName::type_name::<T>()
    );
}
