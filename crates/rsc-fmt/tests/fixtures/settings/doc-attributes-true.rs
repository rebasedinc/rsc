//! The documentation of the file
//!/ also in an inner attribute

/// A comment
/// an attribute
///without a space, and "with" a mark
/// and a raw one
/// with two rows
///
#[doc(hidden)]
fn f() {}

mod m {
    /// a
    pub fn g() {}
}
