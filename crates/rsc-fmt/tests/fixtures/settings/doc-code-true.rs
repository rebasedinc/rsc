/// The code of an example has a layout.
///
/// ```
/// let a = b(c, d);
/// # let hidden   =   1;
/// if a {
///     return;
/// }
/// #
/// let text = "a row
///   of  a text";
/// ```
///
/// ```rust,no_run
/// struct A {
///     b: u8,
/// }
///
/// impl A {
///     fn c(&self) -> u8 {
///         self.b
///     }
/// }
/// fn call() {
///     a_function_with_a_long_name(the_first_argument, the_second_argument, the_third_arg)
/// }
/// ```
///
/// ```ignore
/// let   a = b( c,d );
/// ```
///
/// ```rust
/// let   a = b( c,d ;
/// ```
///
/// ```should_panic, edition2021
/// html! { <b> }
/// let   a = html!( <b>   );
/// ```
///
/// ```no_run
/// let a = "a text that is longer than the columns of a row with code in the documentation of this function";
/// let   b = c;
/// ```
///
/// - An item
///   ```
///   let   a = b;
///   ```
fn f() {
    //! ```
    //! f();
    //! ```
}

/** ```
f( ) ;
``` */
mod m {
    /// ```
    /// fn g() {}
    /// ```
    pub fn g() {}
}
