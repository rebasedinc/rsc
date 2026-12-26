//! The spelling of literals, operators, items, imports, patterns, bounds and gaps, written and from a macro.
#![warn(clippy::almost_complete_range, clippy::builtin_type_shadow, clippy::cfg_not_test)]
#![warn(clippy::decimal_literal_representation, clippy::double_parens, clippy::else_if_without_else)]
#![warn(clippy::field_scoped_visibility_modifiers, clippy::inconsistent_digit_grouping, clippy::inline_modules)]
#![warn(clippy::inline_trait_bounds, clippy::int_plus_one, clippy::just_underscores_and_digits)]
#![warn(clippy::large_digit_groups, clippy::let_with_type_underscore, clippy::mistyped_literal_suffixes)]
#![warn(clippy::mixed_case_hex_literals, clippy::multi_assignments, clippy::multiple_bound_locations)]
#![warn(clippy::needless_arbitrary_self_type, clippy::needless_else, clippy::needless_pub_self)]
#![warn(clippy::needless_raw_string_hashes, clippy::needless_raw_strings, clippy::octal_escapes)]
#![warn(clippy::option_env_unwrap, clippy::partial_pub_fields, clippy::possible_missing_comma)]
#![warn(clippy::possible_missing_else, clippy::precedence, clippy::precedence_bits, clippy::pub_use)]
#![warn(clippy::pub_with_shorthand, clippy::pub_without_shorthand, clippy::redundant_at_rest_pattern)]
#![warn(clippy::redundant_field_names, clippy::redundant_pattern, clippy::redundant_static_lifetimes)]
#![warn(clippy::separated_literal_suffix, clippy::single_char_lifetime_names, clippy::single_component_path_imports)]
#![warn(clippy::suspicious_assignment_formatting, clippy::suspicious_else_formatting)]
#![warn(clippy::suspicious_operation_groupings, clippy::suspicious_unary_op_formatting, clippy::tabs_in_doc_comments)]
#![warn(clippy::unnecessary_self_imports, clippy::unneeded_field_pattern, clippy::unneeded_wildcard_pattern)]
#![warn(clippy::unnested_or_patterns, clippy::unreadable_literal, clippy::unsafe_removed_from_name)]
#![warn(clippy::unseparated_literal_suffix, clippy::unused_rounding, clippy::unused_unit)]
#![warn(clippy::unusual_byte_groupings, clippy::zero_prefixed_literal)]
#![allow(dead_code, unused, unused_parens)]
#[cfg(not(test))]
pub fn library_only() {}
#[cfg_attr(all(), cfg(not(/* retain */ test)))]
pub fn conditional_library() {}
#[cfg_attr(any(), cfg(not(test)))]
pub fn disabled_condition() {}
#[cfg(not(r#test))]
#[allow(clippy::cfg_not_test, reason = "control")]
pub fn quiet_library() {}
#[cfg(any(test, not(test)))]
pub fn both_modes() {}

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
#[warn(clippy::unseparated_literal_suffix)]
pub fn keep_suffix() {
    let _ = (9_87654u32, 9_87654);
}

#[allow(clippy::restriction)]
pub fn keep_grouping() {
    let _ = (2_34567u32, 65536);
    let _ = (r##"hash fallback"##, r"plain", r#"a"b"#, br##"a"b"##);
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

pub fn dropped(Record { x, y: _, z: _, .. }: Record, (_, .., a): (u8, u8, u8)) {}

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
    mod marked { #[cfg(all())] use std; fn next() {} }
    mod called { use core; fn inner() { use self::core::fmt; } }
    pub mod exposed { use core; mod deeper { use std; } }
}

///	One tab.
/** Two	tabs		together. */
pub fn escapes() {
    //	An ordinary comment.
    let _ = ("\012", b"\01", "\\\077", "\0", "\08", "\\033", r"\022", br"\023");
}

#[allow(clippy::tabs_in_doc_comments, clippy::octal_escapes)]
///	Local policy.
pub fn quiet() { let _ = "\044"; }

pub struct Size { width: u8, r#type: u8 }
pub fn size(width: u8, r#type: u8) {
    let _ = Size { width: width, r#type: r#type };
    let _ = Size { width: /* retain */ width, r#type };
    let _ = Size { width: r#type, r#type: (r#type) };
}

#[allow(clippy::separated_literal_suffix)]
pub fn rounding(x: f32) {
    let _ = (1.0_f32.round(), 2.0_f64.ceil(), 1.2e1_f64.floor());
    let _ = 3.0_f32 /* retain */ .round();
    let _ = (x.round(), 2.5_f64.ceil(), (-2.0_f32).floor(), 7.0_f64.trunc());
}

pub fn numbered_bindings(_681: u8) {
    let (mut _682, r#_68_3) = (1, 2);
    let _val2 = 3;
    if let Some(_684) = Some(4) { }
    let _ = |_685: u8| _685;
}

pub const TITLE: &'static str = "label";
pub static BYTES: &'static [u8] = b"meta";
pub const LABEL: & /* retain */ 'static str = "label";
pub const NESTED: Option<&'static str> = None;
pub const SHARED: &'static dyn Send = &1;
pub const PAREN: &'static (&'static u8) = &&1;
pub fn keep_static(label: &'static str) {}

pub fn environment() {
    let _ = option_env!("RSC_UNSET").unwrap();
    let _ = option_env!("RSC_KEY").expect("missing");
    let _ = option_env!("RSC_KEY").unwrap_or("default");
}

pub struct Point { x: i32, y: i32, z: i32 }
pub fn coordinates(a: Point, b: Point) {
    let _ = a.x == b.x && a.y == b.x && a.z == b.z;
    let _ = a.x == b.x && a.y == b.y;
    let _ = a.x != b.x || a.y /* retain */ != b.x;
    let _ = a.x * b.x + a.y * b.y + a.z * b.y;
    let _ = a.x == b.x && a.y == b.z;
    let _ = (a.x - b.x) * (a.y - b.y);
}

pub fn nested_options(x: Option<u8>, row: Row) {
    match x {
        Some(1) | Some(2) | Some(3) => (),
        Some(4) | Some(/* retain */ 5) => (),
        Some(6) | None => (),
        _ => (),
    }
    if let Some(7) | None | Some(8) = x {}
    match row {
        Row(1, 2, 3, 4, 5) | Row(1, 7, 3, 4, 5) => (),
        Row(2, 1, 3, 4, 5) | Row(3, 2, 3, 4, 5) => (),
        _ => (),
    }
}

pub fn bounds(low: u8, high: u8) {
    let _ = low + 1 <= high;
    let _ = low <= high - 1;
    let _ = low - 1 >= high + 1;
    let _ = high >= 0x1 + low;
    let _ = high + /* carry */ 1 <= low;
    let _ = low + 2 <= high;
    let _ = 1 - high >= low;
    let _ = low + 1 < high;
    let _ = b'a' /* letters */ .. b'z';
    let _ = '\x41'..'\u{5a}';
    if let '0'..'9' = '8' {}
    let _ = 'a'..='z';
    let _ = 'b'..'z';
    let _ = 0..9;
}

#[allow(clippy::int_plus_one, clippy::almost_complete_range, reason = "control")]
pub fn quiet_bounds(a: i32, b: i32) {
    let _ = a + 1 <= b;
    let _ = 'A'..'Z';
}

pub fn split<T: Clone + Copy, U: Into<(u8, u16)>, const N: usize>(x: T) -> T
where T: Send, U: Sync, { x }
pub fn lifetime<'long: 'short, 'short, 'other>(x: &'long str) where 'long: 'other {}
pub fn projection<I: Iterator>() where I::Item: Copy {}
pub fn binder<P: Copy>() where for<'any> P: Fn(&'any str) {}
pub fn empty_binder<H: Copy>() where for<'any> H: {}
pub fn guarded<#[cfg(not(feature = "small"))] G: Send>() {}
pub fn unguarded<#[cfg(not(feature = "small"))] G, Q: Send>() {}
pub fn no_inline<V>() where V: Copy {}
pub fn retained<K: /* key */ Clone>() {}
pub fn interior<X: Send + /* keep */ Sync>() {}
pub fn trailing<Y: Copy +>() {}
pub fn empty_colon<Z: >() where Z: Copy {}
pub struct Wrapper<T: Clone>(T);
impl<T: Clone> Wrapper<T> {
    pub fn take(self: Self) {}
    pub fn change(mut self: Self) {}
    pub fn read(#[allow(unused)] self: &Self) {}
    pub fn write<'ctx>(self: &'ctx mut Self) {}
    pub fn pointer(self: Box<Self>) {}
    pub fn borrowed(mut self: &Self) {}
    pub fn comment(self: /* reason */ &mut Self) {}
    pub fn takes(&self, other: Self) {}
}
pub trait Interface {
    fn extra<A: Send>(self: &mut Self, _: A) -> usize;
    fn empty_where<B: Clone>(&self) where;
}
#[automatically_derived]
impl<T: Clone> Wrapper<T> {
    pub fn auto<D: Send>(&self) {}
}
#[allow(clippy::inline_trait_bounds, clippy::multiple_bound_locations, reason = "control")]
pub fn quiet_split<S: Copy>() where S: Send {}
#[allow(clippy::needless_arbitrary_self_type, reason = "control")]
impl<T: Clone> Wrapper<T> { fn quiet_self(self: Self) {} }

pub fn units() -> () { () }
pub fn annotated() -> /* retain */ () { (/* final */) }
pub fn returning() { return (); }
pub fn consume<F: Fn(u8) -> ()>(f: F) {}
pub fn documented() // retain this note
    -> () {}
pub fn continued()
    -> () {}
pub fn one_tuple() -> ((),) { ((),) }
pub fn statement() { (); }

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

// A macro can write its input two times. Each finding of the input counts one time.
macro_rules! twice {
    ($($item:item)*) => {
        mod left { $($item)* }
        mod right { $($item)* }
    }
}
twice! {
    pub struct Held;
    impl Held { pub fn split<T: Copy>(self: &Self) where T: Send, T: Sync {} }
    pub fn execute<F: Fn() -> ()>(f: F) -> () { f(); () }
    pub fn literals(a: u32) { let _ = (1_23456, r##"abc"##, a + 1 << 2); }
    pub mod child { pub use core::fmt; }
}
macro_rules! renames {
    () => { use std::{fmt::{self}, cell::UnsafeCell as Cell, mem::MaybeUninit as Buffer, cell::UnsafeCell as Slot}; }
}
mod renamed { renames!(); }

pub fn shadowed_macro() {
    let _ = option_env!("x").unwrap();
    macro_rules! option_env { ($s:literal) => { Some($s) } }
    let _ = option_env!("x").unwrap();
}

#[clippy::msrv = "1.16"]
pub fn before_shorthand(width: u8, c: char) -> bool {
    let _ = Size { width: width, r#type: 1 };
    let _ = 'a'..'z';
    match c { 'a'..'z' => true, _ => false }
}

// The driver compares columns in characters.
pub fn columns() {
    let é = [8
              -2];
    let ü = [7
             -3];
}
