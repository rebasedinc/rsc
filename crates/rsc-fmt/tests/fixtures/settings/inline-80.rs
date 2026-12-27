#[macro_use] extern crate a;
#[cfg(b)] mod c;
#[cfg(b)] mod d;
#[cfg(b)]
#[e]
mod g;
/// A text
mod h;
#[cfg(all(a_first_feature, a_second_feature, a_third_feature))]
use a_crate::a_module::a_name;
#[cfg(b)]
use a_crate::{
    a_first_function_name, a_fourth_function, a_second_function_name, a_third_function_name,
};
#[cfg(b)] pub use i::{j, k};
#[cfg(b)]
fn l() {}
struct M {
    #[n]
    o: u8,
}
