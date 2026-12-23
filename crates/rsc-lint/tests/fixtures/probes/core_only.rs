//! A crate without `std`.
#![no_std]
#![warn(clippy::empty_loop, clippy::mem_replace_option_with_some, clippy::result_unit_err)]
#![warn(clippy::std_instead_of_core, clippy::unwrap_or_default)]
#![allow(unused)]
use core::mem;
fn a01() { loop {} }
pub fn a02() -> Result<u8, ()> { Err(()) }
fn a03(mut o: Option<u8>) -> Option<u8> { mem::replace(&mut o, Some(1)) }
fn a04(o: Option<u8>) -> u8 { o.unwrap_or(Default::default()) }
