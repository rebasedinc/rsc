actions!(
    editor,
    [
        /// Opens a file.
        Open,
        /// Closes the file.
        Close
    ]
);
commands!(
    view,
    [
        #[cfg(feature = "windows")]
        Show,
        Hide,
    ]
);
fn register() {
    bind(
        menu,
        [
            /// Opens the menu.
            Open,
        ],
    );
    bind([
        /// Shows a single command.
        Show,
    ]);
    let entries = vec![
        // First group
        Open, // Requires a file
        Close,
    ];
    let keys = vec![
        /// Default key
        Escape,
    ];
}
