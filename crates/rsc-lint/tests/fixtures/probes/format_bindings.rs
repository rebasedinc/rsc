//! Shared arguments and custom methods need their allocated strings. Ignore a macro that shadows the standard one.
#![warn(clippy::format_in_format_args, clippy::to_string_in_format_args, clippy::print_literal, clippy::println_empty_string)]
pub struct Label;
impl Label {
    fn to_string(&self) -> String { String::from("label") }
}
pub fn display(x: Label, n: u32) {
    let _ = format!("number {}", n.to_string());
    let _ = format!("{0} {0}", format!("{n}"));
    let _ = format!("{:>5}", format!("{n}"));
    let _ = format!("{}", x.to_string());
    macro_rules! println { ($($arg:tt)*) => {} }
    println!("");
    println!("{}", "label");
    println!("{}", format!("{n}"));
}
