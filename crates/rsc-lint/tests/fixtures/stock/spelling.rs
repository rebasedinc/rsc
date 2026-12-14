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

pub fn numbers() {
    let _ = (
        01,
        01u8,
        00,
        0xf32,
        0xAb_cd_1,
        255_8,
        256_8,
        1.0e0_32,
        1.123456e-3_f64,
        0b1101_1,
        65535,
        1_2345,
        1_23456,
        1.12345_6,
        1_234.12345_6,
        1_23456.12345_6,
        1_2345_67,
        1_000,
        1_000_,
        1_000__,
        1_8,
        1_16,
        1_32,
        1_64,
        0x0000_8,
        0x0000_16,
        0x0000_32,
        0x0000_64,
        0xFFFF_FFFE_7072_6F63u64,
    );
    let _: u128 = 0x12345678_1234_1234_1234_123456789abc;
}

#[allow(clippy::pedantic)]
#[deny(clippy::unseparated_literal_suffix)]
pub fn keep_suffix() {
    let _ = (9_87654u32, 9_87654);
}

#[allow(clippy::restriction)]
pub fn keep_grouping() {
    let _ = (2_34567u32, 65536);
    let _ = r##"hash fallback"##;
}

pub mod scopes {
    pub(self) mod first {}
    pub(in self) mod second {}
    pub(super) mod third {}
    pub(in super) mod fourth {}
    pub(crate) mod fifth {}
    pub(in crate) mod sixth {}
    pub(in crate::scopes) mod nested {}
    pub ( /* reason */ in super ) mod spaced {}
    pub struct Fields {
        pub(self) value: u32,
    }
    pub fn read(item: Fields) -> u32 { item.value }
}

pub fn operators(a: i32, b: i32, p: &i32) -> (i32, i32, i32) {
    let mut x = a;
    x =-x;
    let first = x;
    x =*p;
    let second = x;
    x =!x;
    let _ = a +- b;
    let _ = a -- b;
    let _ = a *-b;
    let mut z = b;
    z = -z;
    let _ = z;
    let _ = a + - b;
    let _ = a +/* gap */- b;
    (first, second, x)
}

pub fn alternatives(a: bool, b: bool, visit: fn(u8)) {
    if a { visit(1) } if b { visit(2) }
    if b { visit(3) } { visit(4); visit(5); }
    if a { visit(5) } else
    if b { visit(6) }
    if b { visit(7) } else
    { visit(8) }
    if a { visit(9) }
    else
    { visit(10) }
    if b { visit(11) }
    /* else if a {} */
    else { visit(12) }
    if a { visit(13) } /* gap */ if b { visit(14) }
    if a { visit(15) };
    if b { visit(16) }
}

pub fn arrays(x: i32, y: i32) {
    let _ = [
        x
        -y,
        y
        *x,
        x
        &y,
        128
          - 2 * x,
        y
        + x,
    ];
    let _ = [x
        -y; 2];
    let _ = [x > y
          && y != x];
    let _ = [
        x.is_positive()
        && y.is_negative(),
    ];
}

pub fn quotes() {
    let _ = (
        r"plain",
        br#"bytes"#,
        cr##"hé"##,
        r#"\d+"#,
        br###"a"b"###,
        r##"r#""#"##,
        r###"r##"ok"#"##"###,
        r####"r##"ok"#"##"####,
        r#"a"b"#,
        r"\path",
        "plain",
    );
}

pub fn precedence_cases(a: u32, b: u32, c: u32, d: u32, tail: String) {
    let _ = a+b << c;
    let _ = a | b >> c;
    let _ = a << b ^ c >> d;
    let _ = a + b & c << d;
    let _ = a >> b % c;
    let _ = a * b << c / d;
    let _ = a - b /* keep */ | c;
    let _ = (a + b) << c;
    let _ = a << b >> c;
    let _ = a | b & c;
    let _ = |s: String| { s }.clone();
    let _ = move |s: &str| -> String { tail.clone() + s }.clone();
}

pub struct Record { pub x: i32, pub y: i32, pub z: i32 }
pub struct Row(pub i32, pub i32, pub i32, pub i32, pub i32);

#[expect(non_camel_case_types, reason = "Compare type parameter names with primitives")]
pub fn shadow<u32>(n: u32) -> u32 { n }
pub fn generic<T>(n: T) -> T { n }

#[expect(non_camel_case_types, non_upper_case_globals, reason = "Separate names, const parameters and arguments")]
pub fn declarations<'a, r#bool, f16, f128, f80, const u8: usize>(source: &'a Option<u32>, _: &Option<u32>) -> &'a Option<u32> { source }

pub fn bindings(pair: (i32, i32), values: &[i32]) {
    let (r#type @ _, ref value @ _) = pair;
    let _ = (r#type, value);
    let [r#match @ ..] = values;
    let _ = r#match;
    let [all @ ..] = values;
    let _ = all;
    let (a /* explanation */ @ _, b) = pair;
    let _ = (a, b);
    if let [_, tail @ ..] = values { let _ = tail; }
}

pub fn fields(s: Record, row: Row, t: (i32,i32,i32,i32,i32)) {
    let Record { x: _, y: _, z: _ } = s;
    let Record { x, y: _, .. } = s;
    let _ = x;
    let Record { y: _, z: _, x } = s;
    let Row(_, _, .., _, _) = row;
    let (a, _, .., _, b) = t;
    let _ = (x, a, b);
    let Record { x, .. } = s;
    let _ = x;
    let (a, .., b) = t;
    let _ = (a, b);
}

pub fn replace(mut p @ _: &mut i32) -> i32 {
    let mut local = *p;
    p = &mut local;
    *p += 1;
    *p
}

pub fn keep(mut p @ _: &mut i32) -> i32 {
    let (first, rest) = std::slice::from_mut(p).split_at_mut(1);
    p = &mut first[0];
    *p += rest.len() as i32;
    *p
}

pub fn more(r: Record, row: Row, pair: (u8, u8), values: &[u8]) {
    let Row(_, /* saved */ .., _, x) = row;
    let _ = x;
    let (mut left @ _, right) = pair;
    left += right;
    let _ = left;
    let [all_days /* reason */ @ ..] = values;
    let _ = all_days;
    let Record { y: _, z, .. } = r;
    let _ = z;
    let closure = |v @ _: i32| v;
    let _ = closure(1);
    let _ = if let 0 | 1 = left { 1 } else { 2 };
}

#[expect(clippy::rest_pattern_accessible_field, reason = "A competing policy on named fields")]
pub fn competing(s: Record, pair: (u32, u32)) {
    let Record { z, x: _, .. } = s;
    let _ = z;
    let (_, ..) = pair;
}

pub fn arms(input: i32) -> i32 {
    match input {
        v @ 0 | v @ _ => v,
    }
}

pub fn reborrow(values: &mut [i32]) {
    let [borrowed @ ..] = values;
    borrowed[0] += 1;
    values[0] += 1;
}

#[allow(clippy::inline_modules, clippy::pub_with_shorthand, clippy::pub_use)]
mod imports {
    pub(crate) use core;
    use std::cell::UnsafeCell as Cell;
    use std::fmt::{self};
    use std::io::{self as pipes};
    use std::mem::{/* retain */ self};
    use std::cell::UnsafeCell as OtherUnsafeCell;
    #[allow(clippy::unsafe_removed_from_name)]
    use std::cell::UnsafeCell as Quiet;
    mod later { use std; use self::std::fmt; }
    mod types { use std; type Text = self::std::string::String; }
    mod grouped { use {core, std}; use self::core::fmt; }
    mod exported { use core; pub use self::core::fmt; }
    mod annotated { use /* keep this */ std; }
    pub mod exposed { use core; mod deeper { use std; } }
}

macro_rules! emit_items {
    ($caller:item) => {
        $caller
        pub mod generated {
            pub fn compute(a: bool, b: bool, p: i32, q: i32) {
                let mut n = 0;
                n =-p;
                let _ = p +- q;
                if a { n = 5; } if b { n = 6; }
                if a { n = 7; } else
                if b { n = 8; } else { }
                let _ = core::hint::black_box((q - p));
            }
        }
    }
}
emit_items! {
    pub fn forwarded(x: i32, y: i32) {
        let result: _ = core::hint::black_box((x + y));
    }
}
