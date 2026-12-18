#![feature(stmt_expr_attributes, proc_macro_hygiene, custom_inner_attributes)]

#[observe::spacing(joint)]
fn joint(a:i32,b:i32)->i32{a+-b}
#[cfg_attr(all(), observe::spacing(alone))]
fn alone(a:i32,b:i32)->i32{a + -b}
#[derive(observe::Observe)]
struct Count([u8; (4i32+-2) as usize]);
#[cfg_attr(all(), observe::spacing(joint))]
mod nested {
    pub fn sum(a:i32,b:i32)->i32{a+-b}
}
fn inner(arg:[i32; (3i32+-1) as usize])->i32 {
    #![observe::spacing(joint)]
    arg[0]
}
fn statements()->i32 {
    #[observe::spacing(joint)] let value=3+-1;
    let next=#[observe::spacing(joint)] {value+-1};
    next
}
macro_rules! check_doc {
    ("First comment.\n*\n") => {};
    ($other:literal) => {compile_error!("documentation text changed");};
}
#[derive(observe::ReadDoc)]
/**First comment.
*
*/
struct Documented;
#[observe::options(first,second,)]
fn with_trailing_comma() {}
macro_rules! spelling { ($($t:tt)*) => {stringify!($($t)*)}; }
const _: [();10] = [(); stringify!(alpha,beta).len()];
const _: [();11] = [(); spelling!(alpha,-beta).len()];
use spelling as vec;
use spelling as assert_eq;
const _: [();4] = [(); vec![1,-2].len()];
// The brace immediately follows the record name. Even one space changes the forwarded string.
const RECORD_TEXT: &str = spelling!(Test{
    field: i32, // comment
});
const _: () = core::assert!(matches!(RECORD_TEXT.as_bytes(), b"Test{ field: i32, }"));
// Forwarding to stringify! exposes a removed gap around :: or a split joint semicolon.
const PATH_TEXT: &str = spelling!(T  ::  TYPE_CONST);
const FIELD_TEXT: &str = spelling!( ( * s ) . a );
const _: () = core::assert!(matches!(FIELD_TEXT.as_bytes(), b"(* s).a"));
const REPEAT_TEXT: &str = vec![(input.first_channel(), input.second_channel(), input.third_channel());-n];
const _: () = core::assert!(matches!(PATH_TEXT.as_bytes(), b"T :: TYPE_CONST"));
const _: () = core::assert!(matches!(REPEAT_TEXT.as_bytes(),
    b"(input.first_channel(), input.second_channel(), input.third_channel());-n"));
const _: [();10] = [(); assert_eq!(1,-2, 3,-4).len()];
macro_rules! concat { ($($t:tt)*) => {stringify!($($t)*)}; }
const _: [();11] = [(); concat!(alpha,-beta).len()];
#[derive(observe::SeeDerive)]
#[derive(Clone)]
struct Sequence;

mod array_rule {
    macro_rules! vec {
        ($($value:literal),+) => { [$($value),+] };
    }
    const _: [&str; 7] = vec!["ipsum","dolor","sit","amet","consectetur","adipiscing","elit"];
    // A trailing comma inside this macro would require another literal. The tuple needs its own comma.
    const _: ([&str; 1],) = (vec!["a single literal that spans the entire argument budget of the enclosing tuple"],);
}

use spelling as assert;
use spelling as debug_assert;
const _: [();73] = [(); assert!(
    application
        .get_sorted_records_by_group(group)
        .contains(&expected_record)
).len()];
const _: [();73] = [(); debug_assert!(application
    .get_sorted_records_by_group(group)
    .contains(&expected_record)).len()];

// A line break between the question mark and dot adds a space to the string.
const _: [(); 88] = [(); assert!(
    application
        .get_sorted_records_by_group(group_with_a_very_long_name)
        .next()?.is_complete
).len()];

// A comma after the last tuple element selects the second arm.
macro_rules! select {
    ({ return ($a:expr, $b:expr, $c:expr); }) => { 1 };
    ({ return ($a:expr, $b:expr, $c:expr,); }) => { 2 };
}
const _: [(); 1] = [(); select!({
    return (DecoderResult::Malformed(1, 0), unread_handle_trail.unread(), handle.written());
})];
const _: [(); 2] = [(); select!({ return (a, b, c,); })];

// Each matcher requires the original punctuation and keywords.
macro_rules! require {
    (for<> $name:ident) => {};
    (fn $name:ident() where {}) => {};
    ($text:literal,) => {};
    ($item:item end) => {};
}
require!(struct Key; end);
require!(enum Choice {} end);
require!(for<> T);
require!(fn run() where {});
require!("value" /**/, /**/);

macro_rules! tokens {
    (1 . 0) => { 1 };
    (1.0) => { 2 };
}
const _: [(); 1] = [(); tokens!(1 . 0)];

// Only the glob imports the function. Dropping ::self would import a second function and shadow the first.
mod names {
    mod parser {
        pub mod token {}
        pub const fn token() -> usize { 2 }
    }
    mod fallback {
        pub const fn token() -> usize { 1 }
    }
    use parser::token::self;
    use fallback::*;
    const _: [(); 1] = [(); token()];
}

// A backslash in a raw string never escapes the next line.
macro_rules! text {
    ($s:literal) => { $s };
}
const _: [(); 25] = [(); text! {r#"
        x \
           y"#}.len()];

// A local cfg_select can read the gaps between tokens in each branch.
macro_rules! cfg_select {
    (_ => {fn $($rest:tt)*}) => {
        const _: () = core::assert!(matches!(stringify!($($rest)*).as_bytes(), b"foo(){} {}"));
    };
    (_ => { x }) => {};
    (unix => {{ use api::{Write, Read}; }}, _ => fallback) => {};
    (_ => $body:tt) => {
        const _: () = core::assert!(matches!(stringify!($body).as_bytes(), b"{{} {}}"));
    };
}
cfg_select! { _ => { fn foo(){} {} } }
cfg_select! { _ => {{} {}}}
cfg_select! { _ => { x } }
cfg_select! { unix => {{ use api::{Write, Read}; }}, _ => fallback }

// An attribute reads commas and rule separators before the compiler expands the macro.
#[observe::punctuation]
macro_rules! record {
    () => {{
        Struct {
            field: (42 + 42),
        };
    }}
}

// The attribute consumes the implementation before type checking.
#[observe::public_alias]
impl Bar {
    pub type Iter<'a, D> = impl DoubleEndedIterator<Item = (SomethingSomethingSomethingLongType<D>)> + ExactSizeIterator + 'a;
}

// A library can export a test attribute. A qualified name can also end in a built-in attribute name.
mod aliases {
    pub use observe::spacing as track_caller;
    use observe::spacing as test;
    #[test(joint)]
    fn check(a:i32,b:i32)->i32{a+-b}
}
#[cfg_attr(all(),aliases::track_caller(joint))]
fn qualified(a:i32,b:i32)->i32{a+-b}

// A block around this invocation must keep the value of the match arm.
macro_rules! text_size {
    ($s:literal) => { $s.len() };
}
const fn message_size(ready:bool)->usize {
    match ready {
        true=>text_size!("cannot enter a task-local scope while the task-local storage is borrowed"),
        false=>0,
    }
}
const _: [();72]=[();message_size(true)];
