use self::local::three;
use super::outer::inner::deep;
use super::outer::inner::other;
use super::outer::side as other_side;
use crate::local::one;
use crate::local::two;
use ::z::v;
use ::z::x::w;
use ::z::y;
use a;
use a::b::c;
use a::b::d;
use a::b::e as f;
pub use a::b::g;
use a::b::*;
use a::b::{self};
pub(crate) use a::h;
pub(crate) use a::i::j;
pub(crate) use a::i::k;
use a::n;
/// Documented.
pub use a::o::p;
/// Documented.
pub use a::o::q;
use a::r::{s, t}; // behind r
use a::u::{/* in the list */ w, x};
#[cfg(unix)]
use a::unix::p;
#[cfg(unix)]
use a::unix::q;
use a::z;
use std::fmt;
use std::io::prelude::*;
use std::io::{self};

use long_name_of_a_crate::first_long_module::first_long_function;
use long_name_of_a_crate::first_long_module::second_long_function;
use long_name_of_a_crate::first_long_module::third_long_function;
use long_name_of_a_crate::second_long_module::first_long_function as another_name;

mod m {
    use super::a::b;
    use super::a::c::d;
    use super::a::c::e;
    use super::a::c::f;
    fn g() {
        use super::h::i;
        use super::h::j;
        use super::h::k; // the last one
        let _ = 0;
    }
}
