fn message() {
    assert!(stderr.contains(
        "Multiple instances contained funcs named `run`, retry with a more specific name: `wasi:cli/run.run@0.2.0`, `some:other/one.run@1.0.0`"
    ));
    assert!(
        message.contains("Failed to find the requested file in the configured directories."),
        "unexpected message"
    );
    assert!(message.contains("All fields should be present"));
}
