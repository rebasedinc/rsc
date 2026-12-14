#![allow(dead_code, unused, unused_parens)]
pub mod items {
    pub use std::fmt::{Debug, Display};
    pub(crate) use std::path::Path;
    pub(self) fn visible() {}
    pub(in self) fn verbose() {}
    pub struct Record { pub value: u32, pub(super) key: i32, other: u32 }
    struct Local(u8, pub u16, pub u32);
    struct Uniform(pub u32, pub u32);
    struct Both(pub(self) u8, pub(in self) u8);
    pub union Bits { pub(crate) word: u32, pub byte: u8 }
    impl Record {
        pub(self) fn inner() {
            pub(super) fn free() {}
        }
    }
    #[allow(clippy::restriction)]
    pub mod quiet { pub use core::fmt; }
    pub struct View<'v, 'long>(pub &'v str, pub &'long str);
    pub fn view<'x>(s: &'x str) -> View<'x, 'x> { View(s, s) }
}

pub fn expressions(a: bool, b: bool, p: i32, q: i32) {
    let mut n: _ = p;
    let mut u = ();
    let mut v = ();
    u = n = 1;
    v = (n = 2);
    u = n += 3;
    v = u = n = 4;
    n =-p;
    let _ = p +- q;
    if a { n = 5; } if b { n = 6; }
    if a { n = 7; } else if b { n = 8; } else if n == 10 { n = 9; }
    if a { n = 11; } else
    if b { n = 12; } else { }
    if b { n = 13; } else { /* explain */ }
    if a { n = 14; } else { n = 15; }
    let _ = [
        p
        -q,
    ];
    let pair = ((p, q));
    let normal = (p, q);
    let _ = core::hint::black_box((p + q));
    let _ = core::hint::black_box((p,),);
    let _ = core::hint::black_box((/* retain */ q));
    let note: /* keep */ _ = p;
    let _: i32 = n;
    #[allow(clippy::let_with_type_underscore)]
    let quiet: _ = 1;
}
