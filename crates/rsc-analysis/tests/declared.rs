//! The types that the syntax of a function states. Each case gives the value of `let probe` and the type that rustc
//! gives it, written by hand. A type that the syntax does not state gives none, so a rule can stay silent.

use rsc_analysis::{Declared, Locals, Type};
use rsc_syntax::{Edition, NodeKind as N};

fn probe(source: &str) -> Option<String> {
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let root = tree.root();
    let statement = root
        .descendants()
        .find(|n| n.kind() == N::Statement && n.text().starts_with(b"let probe = "))
        .expect("a probe statement");
    let value = statement.child_nodes().last().expect("a probe value");
    let function = root
        .descendants()
        .filter(|n| {
            n.kind() == N::Item
                && n.range().start < statement.range().start
                && statement.range().end <= n.range().end
                && n.text().windows(3).any(|w| w == b"fn ")
        })
        .last()
        .expect("a function");
    let declared = Declared::of(root, function, Locals::of(function));
    declared.ty(value).map(|t| match t {
        Type::Stated(name) => name.to_owned(),
        Type::Integer => "{integer}".to_owned(),
        Type::Float => "{float}".to_owned(),
    })
}

#[test]
fn stated_types() {
    let cases = [
        ("fn f(n: u64) { let probe = n; }", Some("u64")),
        ("fn f() { let x: u32 = g(); let y = x; let probe = y; }", Some("u32")),
        ("fn f() { let z = 5; let probe = z; }", Some("{integer}")),
        ("fn f() { let probe = 2.5; }", Some("{float}")),
        ("fn f(n: usize) { for i in 0..n { let probe = i; } }", Some("usize")),
        ("fn f(x: u32) { let probe = (x << 31) & 0xffff_ffff; }", Some("u32")),
        ("fn f(y: u64) { let probe = y as u8; }", Some("u8")),
        ("fn f(a: i16) { let probe = -a; }", Some("i16")),
        ("fn f(a: u8, b: u8) { let probe = a < b; }", Some("bool")),
        ("const LIMIT: usize = 4; fn f() { let probe = LIMIT; }", Some("usize")),
        ("fn f() { let probe = u64::BITS; }", Some("u32")),
        ("fn f() { let probe = i8::MAX; }", Some("i8")),
        (
            "struct S { len: u16 } impl S { fn f(&self) { let probe = self.len; } }",
            Some("u16"),
        ),
        ("struct P(u8, i64); fn f(p: &P) { let probe = p.1; }", Some("i64")),
        (
            "struct S; impl S { fn size(&self) -> u8 { 0 } fn f(&self) { let probe = self.size(); } }",
            Some("u8"),
        ),
        (
            "struct S; impl S { fn make() -> u64 { 0 } fn f() { let probe = Self::make(); } }",
            Some("u64"),
        ),
        ("struct S; impl S { fn f(&self) { let probe = self; } }", Some("S")),
        ("fn helper() -> i32 { 0 } fn f() { let probe = helper(); }", Some("i32")),
        ("fn f(buf: &[u8]) { let probe = buf.len(); }", Some("usize")),
        ("fn f(buf: &[u8; 4]) { let probe = buf[0]; }", Some("u8")),
        ("fn f(v: Vec<u32>) { let probe = v[1]; }", Some("u32")),
        ("fn f(x: &u64) { let probe = *x; }", Some("u64")),
        ("fn f(x: u32) { let probe = x.count_ones(); }", Some("u32")),
        (
            "fn read() -> Result<u16, ()> { Ok(0) } fn f() -> Result<(), ()> { let probe = read()?; Ok(()) }",
            Some("u16"),
        ),
        ("fn f(n: u64) { let n = n as u8; let probe = n; }", Some("u8")),
    ];
    for (source, expected) in cases {
        assert_eq!(probe(source).as_deref(), expected, "{source}");
    }
}

/// Each of these types needs inference, another crate or a pattern, so the syntax states none.
#[test]
fn unstated_types() {
    let cases = [
        "fn f() { let probe = ext(); }",
        "fn f(o: Option<u8>) { match o { Some(v) => { let probe = v; } None => {} } }",
        "fn id<T>(t: T) -> T { t } fn f() { let probe = id(1u8); }",
        "struct S; impl S { fn helper(&self) -> u8 { 0 } } fn f() { let probe = helper(); }",
        "fn f((a, b): (u8, u8)) { let probe = a; }",
        "fn f(v: Vec<u8>) { let probe = v[1..]; }",
        "struct G<T> { t: T } fn f(g: G<u8>) { let probe = g.t; }",
        "trait T { fn f(&self) { let probe = self; } }",
        "fn f(x: u8, y: u16) { let probe = x + y; }",
    ];
    for source in cases {
        assert_eq!(probe(source), None, "{source}");
    }
}
