// first
use b::{c, d::{self, e as f}, *};
#[cfg(unix)]
use b::c; // c
use a;
/* g */ pub use ::a::{r#mod, super::{}};

use std::vec; // last
macro_rules! m { ($a:path) => { use $crate::{b, c}; use $crate::d; use $a as e; }; }
