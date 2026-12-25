//!The documentation of the file

///Documentation without a space
/**
 * Documentation in a block
 */
pub struct A {
    a: u8, //a comment behind a field
    /* A block comment in front of a field */
    b: u8,
}

//A comment without a space behind its mark
//////////////////////////////////////////////////////////////////////////////////////////

/* A block comment
 * with two rows
 */
fn f() {
    /* A block comment without a mark
       in its second row */
    b(/* an argument */ c);
    match a {
        1 => {} /* behind an arm */
        _ => {}
    }
}
