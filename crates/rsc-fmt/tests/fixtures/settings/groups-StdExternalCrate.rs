use b::{c, d};

use crate::z;
extern crate c;
use alloc;
/// Documented.
pub use alloc::s;
use core::u; // behind u
use std::w;

use ::std::x;
// in front of a

// and another row
use a::v;
use {o, std::p};

use self::t::*;
use super::y;
#[cfg(unix)]
use crate::r::q;

mod m {
    use std::l;

    use super::n;
    fn f() {
        use a::j;

        use self::k;
        let _ = 0;
    }
}
