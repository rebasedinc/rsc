#![doc = " The documentation of the file"]
#![doc = "/ also in an inner attribute"]

/// A comment
#[doc = " an attribute"]
#[doc = "without a space, and \"with\" a mark"]
#[doc = r" and a raw one
 with two rows"]
#[doc = ""]
#[doc(hidden)]
fn f() {}

mod m {
    #[doc = " a"] pub fn g() {}
}
