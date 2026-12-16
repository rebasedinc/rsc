#![allow(unused)]
/// Calls ['other'] from the example.
pub fn link() {}
/// Calls [`other`](other).
pub fn other() {}
/// See [the example] (https://example.com).
pub fn gap() {}
/// The FooBar helper calls check_input.
/// Another line ends here.  
/// Continue with this sentence.
pub fn markdown(){}
/// A sentence with a dangling note[^1].
pub fn notes(){}
/// * First item
/// second line
/// * Second item
///       long indentation
pub fn list(){}
/// The first sentence has no end
///
/// The next sentence ends here.
pub fn punctuation(){}
/// A reference [text][site].
///
/// * [site]: https://example.com
pub fn nested(){}
///
pub fn blank(){}
///! Module documentation.
pub mod module{}
/// Executes the operation.
pub fn fallible() -> Result<(),u32> { Err(1) }
/// Checks the condition.
pub fn check(v:bool){assert!(v);}
/// Changes a counter.
pub unsafe fn unsafe_fn(){}
/// # Safety
///
/// The caller must wait.
pub fn safe_fn(){}
/// A short introduction.
///
/// ```
/// fn main() {
///     let i = 6;
///     assert_eq!(i, 6);
/// }
/// ```
pub fn main_fn(){}
/// A test case.
///
/// ```
/// #[test]
/// fn check_it() { assert!(true); }
/// ```
pub fn test_fn(){}
#[doc = include_str!("bindings.rs")]
pub struct Include;
/// This paragraph describes how the caller supplies an input value and receives the result after the operation finishes.
/// It includes a second sentence to show the cost of keeping unrelated details in the same long opening paragraph.
/// The remaining text covers error handling for empty inputs and cases in which the caller has to stop.
pub fn long(){}
/// An example.
pub fn good(){}
/// See [the source](https://example.com/one
/// /two).
pub fn broken(){}
/// Use [`other`](other)`()` here.
pub fn adjacent(){}
