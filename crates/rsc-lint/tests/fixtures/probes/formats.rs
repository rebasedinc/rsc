//! Arguments and options of format strings in the macros of the standard library.
#![warn(clippy::useless_borrows_in_formatting, clippy::unused_format_specs, clippy::uninlined_format_args)]
#![allow(unused, unreachable_code)]
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, OsStr};
use std::fmt::{Debug, Display, Write as _};
use std::ops::{Index, Range};
use std::path::{Path, PathBuf};
use std::rc::Rc;

struct Captures;
impl Index<usize> for Captures {
    type Output = str;
    fn index(&self, _: usize) -> &str {
        ""
    }
}
struct Open {
    len: usize,
    text: str,
}
struct Nested {
    first: u8,
    last: Open,
}
struct Sized2 {
    a: u8,
    b: Box<str>,
}
struct Tuple(u8, [u8]);
struct Generic<T: ?Sized> {
    a: u8,
    t: T,
}
struct Own {
    s: String,
}
impl std::ops::Deref for Own {
    type Target = str;
    fn deref(&self) -> &str {
        &self.s
    }
}

fn values(a: u8, s: &str, t: String, v: Vec<u8>, c: Captures, m: HashMap<u8, u8>, n: BTreeMap<u8, String>) {
    println!("{}", &a);
    println!("{}", &&a);
    println!("{}", &s);
    println!("{}", &t);
    println!("{}", &mut a.clone());
    println!("{}", &*s);
    println!("{}", &*t);
    println!("{}", &s[..1]);
    println!("{}", &&s[..1]);
    println!("{}", &t[1..]);
    println!("{:?}", &v[1..]);
    println!("{:?}", &v[0]);
    println!("{}", &v[0]);
    println!("{}", &c[1]);
    println!("{}", &m[&1]);
    println!("{}", &n[&1]);
    println!("{}", (&a));
    println!("{}", (&(a)));
    println!("{}", &(a));
    println!("{}", &a.max(1));
    println!("{}", &{ a });
    println!("{}", &format!("a"));
    println!("{:?}", &(a, 1));
    println!("{:?}", &[a, 1]);
    println!("{:?}", &[a, 1][..]);
}

fn unsized_places(o: &Open, n: &Nested, b: &Sized2, t: &Tuple, g: &Generic<str>, w: Own, r: &Range<usize>, v: Vec<u8>) {
    println!("{}", &o.text);
    println!("{}", &o.len);
    println!("{}", &n.last.text);
    println!("{}", &n.first);
    println!("{}", &b.b);
    println!("{}", &*b.b);
    println!("{:?}", &t.1);
    println!("{:?}", &t.0);
    println!("{}", &g.t);
    println!("{}", &g.a);
    println!("{}", &*w);
    println!("{:?}", &v[r.clone()]);
    println!("{:?}", &r);
    println!("{:?}", &*r);
}

fn generics<T: Display, U: Display + ?Sized>(t: T, u: &U, d: &dyn Display, b: Box<dyn Display>, rc: Rc<str>) {
    println!("{}", &t);
    println!("{}", &u);
    println!("{}", &*u);
    println!("{}", &d);
    println!("{}", &*d);
    println!("{}", &b);
    println!("{}", &*b);
    println!("{}", &rc);
    println!("{}", &*rc);
}

fn paths(p: &Path, q: PathBuf, o: &OsStr, c: &CStr, w: Cow<'_, str>) {
    println!("{:?}", &p);
    println!("{:?}", &*p);
    println!("{:?}", &q);
    println!("{:?}", &*q);
    println!("{:?}", &o);
    println!("{:?}", &*c);
    println!("{}", &w);
    println!("{}", &*w);
}

fn uses(a: u8, b: usize, f: f64) {
    println!("{0} {0}", &a);
    println!("{0} {0:?}", &a);
    println!("{x} {x}", x = &a);
    println!("{x}", x = &a);
    println!("{:p}", &a);
    println!("{0:p} {0}", &a);
    println!("{:x}", &a);
    println!("{:1$}", a, &b);
    println!("{:.*}", &b, f);
    println!("{:.1$}", &f, &b);
    println!("{:w$.p$}", &f, w = &b, p = &b);
    println!("{:>1$}", &a, b);
    assert!(a == 1, "{}", &a);
    assert_eq!(a, 1, "{}", &a);
    panic!("{}", &a);
    let _ = format!("{}", &a);
    let mut s = String::new();
    write!(s, "{}", &a);
    writeln!(&mut s, "{}", &a);
}

fn options(a: u8, f: f64) {
    println!("{:5}", format_args!("a"));
    println!("{:.3}", format_args!("a"));
    println!("{:?}", format_args!("a"));
    println!("{}", format_args!("a"));
    println!("{:>5}", format_args!("a"));
    println!("{:<}", format_args!("a"));
    println!("{:+}", format_args!("a"));
    println!("{:#?}", format_args!("a"));
    println!("{:05}", format_args!("a"));
    println!("{:.*}", 3, format_args!("a"));
    println!("{:1$}", format_args!("a"), 5);
    println!("{x:5}", x = format_args!("a"));
    println!("{:5}", &format_args!("a"));
    println!("{:5}", (format_args!("a")));
    println!("{:02x}", a);
    println!("{:#02x}", a);
    println!("{:#03x}", a);
    println!("{:#04x}", a);
    println!("{:#1b}", a);
    println!("{:#2o}", a);
    println!("{:#02X}", a);
    println!("{:2e}", f);
    println!("{:3E}", f);
    println!("{:4e}", f);
    println!("{:2p}", &a);
    println!("{:#2p}", &a);
    println!("{:1?}", a);
    println!("{:#1?}", a);
    println!("{a:#02x}");
}

fn inline(a: u8, b: usize, f: f64, s: &str) {
    println!("{}", a);
    println!("{:1$}", a, b);
    println!("{:.1$}", f, b);
    println!("{:.*}", b, f);
    println!("{:1$.2$}", f, b, b);
    println!("{:.*} {}", b, f, a);
    println!("{:1$}", a, 5);
    println!("{:.*}", 5, f);
    println!("{:w$}", a, w = b);
    println!("{x:w$}", x = a, w = b);
    println!("{0:1$} {0}", a, b);
    println!("{0:0$}", b);
    println!("{:>1$}", s, b);
    println!("{:#?}", a);
    println!("{:?}", a,);
    println!("{:5}", a);
    println!("{:05}", a);
    println!("{:?} {}", a, 5);
    println!("{ }", a);
    println!("{0 }", a);
    println!("{:?}", a.max(1));
    println!("a{:1$}b", a, b);
    println!("{:\t>1$}", a, b);
}

fn asserted(a: u8, b: bool) {
    assert!(a == 1, "{}", &a);
    assert!(b, "{}", &a);
    assert!(b, "{}", a);
    assert!(b, "a {:?} c", &&a);
    debug_assert!(b, "{}", &a);
    debug_assert!(b, "{}", a);
    assert_eq!(a, 1, "{}", &a);
    assert_ne!(a, 1, "{}", a);
    debug_assert_eq!(a, 1, "{}", &a);
    if b {
        unreachable!("{}", &a);
    }
    if b {
        todo!("{}", &a);
    }
    if b {
        unimplemented!("{}", &a);
    }
    assert!(b, "{:#02x}", a);
    assert!(b, "{:5}", format_args!("a"));
    eprintln!("{}", &a);
    dbg!(format!("{}", &a));
    let v = vec![format!("{}", &a)];
}
#[test]
fn t() {
    let a = 1;
    assert!(a == 1, "{}", &a);
}

fn plain(a: u8, b: bool, p: &str) {
    panic!("{}", a);
    panic!("{}", a,);
    panic!("{}", &a);
    panic!("a {}", a);
    panic!("a {}", &a);
    panic!("{0}", a);
    panic!("{0}", &a);
    panic!("{:?}", a);
    panic!("{:?}", &a);
    panic!("{:#02x}", a);
    panic!("{x}", x = a);
    panic!("{} {}", a, a);
    panic!("{}", format_args!("a {}", a));
    std::panic!("a {}", a);
    core::panic!("a {}", a);
    std::panic!("{}", a);
}
fn asserts(a: u8, b: bool) {
    assert!(b, "{}", a);
    assert!(b, "{}", a,);
    assert!(b, "{}", &a);
    assert!(b, "a {}", a);
    assert!(b, "a {}", &a);
    assert!(b, "{0}", a);
    assert!(b, "{:?}", a);
    assert!(b, "{:?}", &a);
    assert!(b, "{:#02x}", a);
    assert!(b, "{:#02x}", &a);
    debug_assert!(b, "{}", a);
    debug_assert!(b, "a {}", a);
    debug_assert!(b, "a {}", &a);
    assert_eq!(a, 1, "{}", a);
    assert_eq!(a, 1, "a {}", a);
    assert_ne!(a, 1, "{}", &a);
    debug_assert_ne!(a, 1, "{}", &a);
}
fn others(a: u8, b: bool) {
    todo!("{}", a);
    todo!("a {}", a);
    todo!("a {}", &a);
    todo!("a {:#02x}", a);
    todo!("a {:2}", format_args!("a"));
    unimplemented!("{}", a);
    unimplemented!("a {}", a);
    unimplemented!("a {}", &a);
    unreachable!("{}", a);
    unreachable!("a {}", a);
    unreachable!("a {}", &a);
    println!("{}", format_args!("a {}", a));
    println!("{}", format_args!("a {}", &a));
    let _ = format!("{}", format!("a {}", a));
    println!("{}", format_args!("{}", format_args!("a {}", a)));
}

fn spaced(a: u8, b: usize) {
    println!("{0 }", a);
    println!("{ }", a);
    println!("{x }", x = a);
    println!("{0 :?}", a);
}
fn specs(a: u8) {
    println!("{:5}", (format_args!("a")));
    println!("{:5}", &(format_args!("a")));
    println!("{:5}", &&format_args!("a"));
    let f = format_args!("a");
    println!("{:5}", (f));
    println!("{:5}", &f);
    println!("{f:5}");
}
