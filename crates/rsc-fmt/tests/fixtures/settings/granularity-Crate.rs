use self::local::three;
use super::outer::{
    inner::{deep, other},
    side as other_side,
};
use crate::local::{one, two};
use ::z::{v, x::w, y};
pub use a::b::g;
/// Documented.
pub use a::o::{p, q};
use a::r::{s, t}; // behind r
use a::u::{/* in the list */ w, x};
#[cfg(unix)]
use a::unix::{p, q};
use a::{
    self,
    b::{self, c, d, e as f, *},
    n, z,
};
pub(crate) use a::{
    h,
    i::{j, k},
};
use std::{
    fmt,
    io::{self, prelude::*},
};

use long_name_of_a_crate::{
    first_long_module::{first_long_function, second_long_function, third_long_function},
    second_long_module::first_long_function as another_name,
};

mod m {
    use super::a::{
        b,
        c::{d, e, f},
    };
    fn g() {
        use super::h::{i, j, k}; // the last one
        let _ = 0;
    }
}
