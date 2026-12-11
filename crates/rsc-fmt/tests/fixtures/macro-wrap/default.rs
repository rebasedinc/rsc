fn describe(error: DecoderError, f: &mut Writer) {
    match error {
        DecoderError::NotNewlineAfterP7Magic(c) => f.write_fmt(format_args!(
            "Expected newline after P7 magic, got {c:#04X?}"
        )),
        _ => f.write_str("unknown"),
    }
}

fn macros() {
    foo(format_args!(
        "a string whose width forces a break inside the macro body"
    ));
    foo(
        format_args!("a string whose width forces a break inside the macro body"),
        flag,
    );
    foo(
        flag,
        format_args!("a string whose width forces a break inside the macro body"),
    );
    wrap(inner(opaque!(
        r#"a literal containing a comma, and a closing delimiter )"#
    )));
    foo(opaque![
        "a long literal that stays with the following identifier in a bracket group",
        name,
    ]);
    log::trace!(
        "an unexpected event arrived while reading the clipboard: {:?}",
        event.field
    );
}
fn punctuation() {
    assert_eq!(
        left.member, right,
        "the expected comparison has this very long format string {}",
        detail
    );
    foo(format_args!(
        "a string whose width forces a break inside the macro body"
    ));
}
