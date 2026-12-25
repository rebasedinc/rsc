use super::outer::{inner::{deep, other}, side as other_side};
use std::{io::{self, prelude::*}, fmt};
use a;
use a::{n, b::{self}};
use a::b::{d, c};
use a::b::e as f;
use a::b::*;
use std::fmt;
pub use a::b::g;
pub(crate) use a::{i::j, h};
pub(crate) use a::i::k;
use ::z::{y, x::w};
use ::z::v;
use crate::local::{two, one};
use self::local::three;
#[cfg(unix)]
use a::unix::{q, p};
/// Documented.
pub use a::o::{q, p};
use a::r::{s, t}; // behind r
use a::u::{x, /* in the list */ w};
use a::z;

use long_name_of_a_crate::{first_long_module::{first_long_function, second_long_function, third_long_function}};
use long_name_of_a_crate::second_long_module::first_long_function as another_name;

mod m {
    use super::a::{c::{e, d}, b};
    use super::a::c::f;
    fn g() {
        use super::h::{j, i};
        use super::h::k; // the last one
        let _ = 0;
    }
}
