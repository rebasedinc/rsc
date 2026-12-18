use a; // one
       // two
use b;
use d; // one
       // two
use c;

use e; // one
       // two
       // three
fn f() {}
extern crate g; // one
                // two
fn h() {}
use i::{j, k}; /* one */
// two
fn l() {}
use std::{
    any::TypeId,
    marker::PhantomData,
    mem::{self, ManuallyDrop},
}; // first
   // second
fn m() {}
