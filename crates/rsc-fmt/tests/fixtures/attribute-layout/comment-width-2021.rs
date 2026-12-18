#[test]
// The test runner saves the failing case in the current directory.
// The sandbox does not allow writes here.
#[cfg(unix)]
fn local() {}
#[test] // One row.
// Two rows.
#[cfg(windows)]
fn short() {}
#[test] // One row.
        // Two rows.
fn last() {}
struct Entry {
    #[cfg(unix)]
    // Pass the original file descriptor to the child after the parent closes its copy.
    file: File,
}
fn run() {
    #[allow(unused)]
    // Pass the original file descriptor to the child after the parent closes its copy.
    let file = open();
    #[cfg(unix)]
    // Pass the original file descriptor to the child after the parent closes its copy.
    pass(file);
    #[cfg(unix)] // One row.
                 // Two rows.
    pass!(file);
}
