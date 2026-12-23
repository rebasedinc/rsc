fn write_report() {
    write!(
        dst,
        "Generate a diagnostic report for the selected workspace and include all dependent modules"
    )
    .expect("cannot fail");
    write!(
        dst,
        "Generate a diagnostic report for the selected workspace and include all dependent modules now."
    )
    .expect("cannot fail");
}
