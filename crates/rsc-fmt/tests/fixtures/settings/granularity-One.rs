pub use a::b::g;
/// Documented.
pub use a::o::{p, q};
use a::r::{s, t}; // behind r
use a::u::{/* in the list */ w, x};
#[cfg(unix)]
use a::unix::{p, q};
pub(crate) use a::{
    h,
    i::{j, k},
};
use {
    self::local::three,
    super::outer::{
        inner::{deep, other},
        side as other_side,
    },
    crate::local::{one, two},
    ::z::{v, x::w, y},
    a::{
        self,
        b::{self, c, d, e as f, *},
        n, z,
    },
    std::{
        fmt,
        io::{self, prelude::*},
    },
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
