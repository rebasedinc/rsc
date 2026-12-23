//! A crate that needs a nightly feature is checked like each other crate.
#![feature(never_type, try_blocks)]
#![warn(clippy::double_must_use, clippy::needless_return, clippy::bool_comparison, clippy::len_zero)]
#![allow(unused)]

#[must_use]
pub fn a01() -> Result<u8, !> {
    Ok(1)
}

pub fn a02(value: Option<u8>) -> Option<u8> {
    let sum: Option<u8> = try { value? + 1 };
    return sum;
}

pub fn a03(values: &[u8], open: bool) -> bool {
    let all: Option<bool> = try { values.len() == 0 };
    all == Some(true) && open == true
}

pub fn a04(value: Option<u8>) -> Option<u8> {
    let sum: Option<u8> = try {
        if value? == 0 {
            return None;
        }
        1
    };
    sum
}
