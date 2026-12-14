fn refusal() {
    return Err(
        "This operation requires the current session to remain active while the user \
    chooses an output file."
            .to_string(),
    );
}
fn choose() {
    let query =
        "SELECT working_directory, created_at, workspace_id, location, last_opened FROM workspaces
  WHERE workspace_id = ?";
    let existing_message =
        "This operation requires the current session to remain active while the user \
    chooses an output file.";
}
fn control() {
    return Err("Short first row\
    followed by more text and a method on its own line."
        .into());
}
fn raw() {
    let raw_message = r#"The name of the selected folder appears on this line before the user confirms the
new location."#;
}
