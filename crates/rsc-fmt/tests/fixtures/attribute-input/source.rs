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
const _: [();10] = [(); spelling!(alpha,beta).len()];
use spelling as vec;
use spelling as assert_eq;
const _: [();3] = [(); vec![1,2].len()];
const _: [();8] = [(); assert_eq!(1,2, 3,4).len()];
macro_rules! concat { ($($t:tt)*) => {stringify!($($t)*)}; }
const _: [();10] = [(); concat!(alpha,beta).len()];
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
