//! Only an empty literal can disappear. A variable with the same contents must stay.
#![warn(clippy::print_literal, clippy::println_empty_string, clippy::write_literal, clippy::write_with_newline)]
#![warn(clippy::writeln_empty_string, clippy::useless_format, clippy::use_debug, clippy::print_stdout, clippy::print_stderr)]
pub fn print(mut out: impl std::io::Write, n: u32) {
    println!("");
    eprintln!("value: {}", "word");
    println!("{n:?}");
    let _ = write!(out, "line\n");
    let _ = writeln!(out, "");
    let _ = writeln!(out, "{}", "word");
    let _ = format!("constant");
    let value = "";
    let _ = writeln!(out, "{}", value);
}
// Removing a literal must preserve the indexes of the width, precision and value.
pub fn positions(mut out: impl std::io::Write, n: f32) {
    let _ = writeln!(out, "tag {0} {1:3$.2$}", "{x}", n, 2, 6);
    let _ = write!(out, "{b} {a}", a = "head", b = "tail");
    let _ = write!(out, "{0} {0}", "twice");
    let _ = write!(out, r"{}", "\r");
    let _ = write!(out, r"{}", "\u{2192}");
    let _ = writeln!(out, /* keep */ "");
}
// The apostrophe needs no escape inside a raw string. A real newline must survive a change of quoting.
pub fn quoting(mut out: impl std::io::Write) {
    let _ = writeln!(out, r"{}", '\'');
    let _ = writeln!(out, "{}", r#"first
"second""#);
}
