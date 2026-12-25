use self::local::three;
use super::outer::inner::{deep, other};
use super::outer::side as other_side;
use crate::local::{one, two};
use ::z::x::w;
use ::z::{v, y};
pub use a::b::g;
use a::b::{self, c, d, e as f, *};
pub(crate) use a::h;
pub(crate) use a::i::{j, k};
/// Documented.
pub use a::o::{p, q};
use a::r::{s, t}; // behind r
use a::u::{/* in the list */ w, x};
#[cfg(unix)]
use a::unix::{p, q};
use a::{self, n, z};
use std::fmt;
use std::io::prelude::*;
use std::io::{self};

use long_name_of_a_crate::first_long_module::{
    first_long_function, second_long_function, third_long_function,
};
use long_name_of_a_crate::second_long_module::first_long_function as another_name;

mod m {
    use super::a::b;
    use super::a::c::{d, e, f};
    fn g() {
        use super::h::{i, j, k}; // the last one
        let _ = 0;
    }
}
