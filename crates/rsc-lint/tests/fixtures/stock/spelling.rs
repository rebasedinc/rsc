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
