//! The rules on the arms of a `match`: guards, nested matches, numbers, texts, references and wildcards.
#![warn(clippy::redundant_guards, clippy::collapsible_match, clippy::match_overlapping_arm, clippy::match_same_arms)]
#![warn(clippy::match_str_case_mismatch, clippy::match_ref_pats, clippy::wildcard_in_or_patterns)]
#![warn(clippy::match_wildcard_for_single_variants, clippy::wildcard_enum_match_arm, clippy::match_wild_err_arm)]
#![warn(clippy::rest_pat_in_fully_bound_structs)]
#![allow(unused)]
use std::borrow::Cow;
#[derive(Clone, Copy, PartialEq)]
pub enum E {
    A(u8),
    B,
    C { x: u8 },
}
#[derive(PartialEq)]
pub struct S {
    a: u8,
    b: (u8, u8),
}
#[non_exhaustive]
pub enum Open {
    A,
    B(u8, u8),
    C,
}
pub struct Own(u8);
impl PartialEq for Own {
    fn eq(&self, other: &Self) -> bool {
        self.0 != other.0
    }
}
fn f(_: u8) -> u8 {
    1
}
fn g() -> Option<u8> {
    None
}

pub fn guards(o: Option<u8>, e: E, s: S, t: (u8, u8), v: &[u8], c: Cow<'_, str>, r: Option<&str>, l: Option<&[u8]>) {
    match o { Some(x) if x == 1 => f(0), _ => 1 };
    match o { Some(x) if 1 == x => f(0), _ => 1 };
    match o { Some(x) if x == 1 => f(x), _ => 1 };
    match o { Some(x) if (x == 1) => f(0), _ => 1 };
    match o { Some(x) if matches!(x, 1 | 2) => f(0), _ => 1 };
    match o { Some(x) if matches!(x, 1 | 2 if o.is_some()) => f(0), _ => 1 };
    match o { Some(x) if matches!(x, y if y > 1) => f(0), _ => 1 };
    match o { Some(x) if let 1..=3 = x => f(0), _ => 1 };
    match o { Some(x) if x == f(0) => f(0), _ => 1 };
    match o { Some(x) if x == 1 && o.is_some() => f(0), _ => 1 };
    match o { Some(ref x) if x == &1 => f(0), _ => 1 };
    match o { Some(ref x) if *x == 1 => f(0), _ => 1 };
    match o { Some(mut x) if x == 1 => f(0), _ => 1 };
    match o { Some(x @ 1..=9) if x == 1 => f(0), _ => 1 };
    match e { E::C { x } if x == 1 => f(0), _ => 1 };
    match e { E::C { x: y } if y == 1 => f(0), _ => 1 };
    match e { x if x == E::B => f(0), _ => 1 };
    match e { x if x == E::A(1) => f(0), _ => 1 };
    match s { S { a, b } if b == (1, 2) => f(0), _ => 1 };
    match s { S { a, ref b } if b == &(1, 2) => f(0), _ => 1 };
    match s { S { mut a, .. } if a == 1 => f(0), _ => 1 };
    match t { (x, y) if x == 1 => f(y), _ => 1 };
    match (t, o) { ((x, _), Some(y)) if y == 1 => f(x), _ => 1 };
    match v { [x, ..] if *x == 1 => f(0), _ => 1 };
    match v { x if x.is_empty() => f(0), _ => 1 };
    match v { x if x.starts_with(&[1, 2]) => f(0), _ => 1 };
    match v { x if x.starts_with(&[1, 2,]) => f(0), _ => 1 };
    match v { x if x.ends_with(&[1, 2]) => f(0), _ => 1 };
    match v { x if x.ends_with(&[]) => f(0), _ => 1 };
    match l { Some(x) if x.is_empty() => f(0), _ => 1 };
    match r { Some(x) if x.is_empty() => f(0), _ => 1 };
    match r { Some(x) if x == "a" => f(0), _ => 1 };
    match r { Some(x) if x == c => f(0), _ => 1 };
    match c.clone() { x if x == "a" => f(0), _ => 1 };
    match c { x if x == Cow::Borrowed("a") => f(0), _ => 1 };
    match Own(1) { x if x == Own(1) => f(0), _ => 1 };
    match &o { &Some(x) if matches!(x, 1 | 2) => f(0), _ => 1 };
    match (&t.0, 1) { (&x, _) if matches!(x, 1 | 2) => f(0), _ => 1 };
}
const fn constant(r: &str) -> u8 {
    match r { x if x.is_empty() => 1, _ => 2 }
}

pub fn nested(o: Option<Option<u8>>, e: E, r: &Option<Option<u8>>, b: bool, p: Result<Option<u8>, u8>) -> u8 {
    match o { Some(x) => match x { Some(y) => f(y), _ => 2 }, None => 2 };
    match o { Some(x) => match x { Some(y) => f(y), _ => 3 }, None => 2 };
    match o { Some(x) => match x { Some(y) if y > 1 => f(y), _ => 2 }, None => 2 };
    match o { Some(x) => if let Some(y) = x { f(y) } else { 2 }, _ => 2 };
    match o { Some(x) => { match x { Some(y) => { f(y); } _ => {} } } _ => {} }
    if let Some(x) = o { if let Some(y) = x { f(y); } }
    if let Some(x) = o { if let Some(y) = x { f(y); f(x.unwrap()); } }
    if let Some(x) = o { if let Some(y) = x { f(y) } else { 2 } } else { 2 };
    if let Some(x) = o { match x { Some(y) => f(y), None => return 1 } } else { return 1; };
    match r { Some(x) => match *x { Some(y) => f(y), _ => 2 }, None => 2 };
    match r { Some(x) => match &x { Some(y) => f(*y), _ => 2 }, None => 2 };
    match p { Ok(x) => match x { Some(y) => f(y), _ => 2 }, Err(_) => 3 };
    match o { Some(x) => { if b { f(1) } else { 2 } } _ => 2 };
    match o { Some(x) => { if b { f(1) } else { 3 } } _ => 2 };
    match o { Some(x) => if b || x.is_none() { f(1) } else { 2 }, _ => 2 };
    match o { Some(x) if b || x.is_some() => { if x == Some(1) { f(1); } } _ => {} }
    match o { Some(x) => { if x.is_some() { f(1); } } None => {} }
    match e { E::A(x) => { if x == 1 { f(1); } } E::B => {} _ => {} }
    match e { E::A(x) => { if b { f(1); } } E::B => { f(2); } _ => {} }
    match o {
        // A comment.
        Some(x) => {
            // Another comment.
            if b {
                f(1);
            }
        }
        _ => {}
    }
    match o {
        Some(x) => {
            (if b {
                f(1);
            })
        }
        _ => {}
    }
    1
}

const LIMIT: u8 = 4;
pub fn numbers(x: u8, i: i32, c: char) {
    match x { 0..=5 => 1, 5..=9 => 2, _ => 3 };
    match x { 0..5 => 1, 5..=9 => 2, _ => 3 };
    match x { 3 => 1, 0..=9 => 2, _ => 3 };
    match x { 0 => 1, ..5 => 2, _ => 3 };
    match x { 0..=LIMIT => 1, 4.. => 2, _ => 3 };
    match x { 0..=5 if i > 1 => 1, 5..=9 => 2, _ => 3 };
    match x { b'0'..=b'9' => 1, b'9'..=b'a' => 2, _ => 3 };
    match i { -5..=-1 => 1, -1..=1 => 2, _ => 3 };
    match i { ..=0 => 1, 0.. => 2 };
    match i { 0..=5 | 20 => 1, 5..=9 => 2, _ => 3 };
    match c { 'a'..='f' => 1, 'f'..='z' => 2, _ => 3 };
}

pub fn same(e: E, o: Option<u8>, x: u8, t: (u8, bool), p: &E) -> u8 {
    match e { E::A(_) => 1, E::B => 1, E::C { .. } => 2 };
    match e { E::A(_) => 1, E::B => 2, _ => 1 };
    match e { E::A(y) | E::C { x: y } => f(y), E::B => 2 };
    match e { E::A(y) => f(y), E::C { x: y } => f(y), E::B => 2 };
    match e { E::A(y) => f(y), E::C { x: z } => f(z), E::B => 2 };
    match e { E::A(y) => f(1), E::C { x: y } => f(1), E::B => 2 };
    match x { 1 => 1, 2..=5 => 2, 6 => 1, _ => 3 };
    match x { 1 => 1, 1..=5 => 2, 5 => 1, _ => 3 };
    match x { 1 => 1, 2 => 1, 3 => 1, _ => 3 };
    match x { 1 if o.is_some() => 1, 2 if o.is_some() => 1, _ => 3 };
    match t { (1, _) => 1, (_, true) => 2, (3, false) => 1, _ => 3 };
    match t { (1, _) => 1, (2, true) => 2, (3, false) => 1, _ => 3 };
    match p { E::A(y) => *y, E::C { x } => *x, E::B => 2 };
    match x { 1 => { let a = x; a } 2 => {
            let a = x;
            a
        } _ => 3 };
    match x {
        1 => 1,
        #[allow(clippy::match_same_arms)]
        2 => 1,
        3 => 1,
        _ => 3,
    }
}

pub fn texts(s: &str, o: String) {
    match s.to_lowercase().as_str() { "abc" => 1, "aBc" => 2, _ => 3 };
    match &*s.to_ascii_uppercase() { "ABC" | "aBC" => 1, _ => 3 };
    match &s.to_uppercase()[1..] { "Ä" => 1, "ä" => 2, _ => 3 };
    match &s.to_ascii_uppercase()[1..] { "ä" => 1, _ => 3 };
    match o.to_lowercase().trim() { r"ABC" => 1, _ => 3 };
    match o.to_lowercase().trim() { r#"A"C"# => 1, _ => 3 };
    match o.to_lowercase().trim() { "A\tC" => 1, _ => 3 };
    match o.trim() { "ABC" => 1, _ => 3 };
    match s.trim_start_matches(|c: char| c.to_lowercase().count() > 1) { "ABC" => 1, _ => 3 };
}

pub fn references(o: &Option<u8>, x: u8, e: E) -> u8 {
    match o { &Some(_) => 1, &None => 2 };
    match &Some(x) { &Some(_) => 1, &None => 2 };
    match &(x + 1) { &1 => 1, &2 => 1, _ => 2 };
    match o { &Some(_) => 1, _ => 2 };
    match o { &Some(_) => 1, None => 2 };
    match o.as_ref() { Some(&1) => 1, _ => 2 };
    match if x > 1 { o } else { &None } { &Some(1 | 2) => 1, &(Some(3) | None) => 2, _ => 3 };
    match { o } { &Some(_) => 1, &None => 2 }
}

pub fn wildcards(e: E, o: Option<u8>, w: Open, x: u8, p: &E, k: std::io::ErrorKind) -> u8 {
    match x { 1 | _ => 1 };
    match o { Some(1) | _ => 1 };
    match k { std::io::ErrorKind::NotFound | _ => 1 };
    match w { Open::A | _ => 1 };
    match e { E::A(_) => 1, _ => 2 };
    match e { E::A(_) => 1, E::B => 3, _ => 2 };
    match e { E::A(1) => 1, E::B => 3, _ => 2 };
    match e { E::A(_) => 1, E::B => 3, y => f(match y { E::C { x } => x, _ => 2 }) };
    match e { E::A(_) => 1, E::B if x > 1 => 3, _ => 2 };
    match e { E::B | E::C { .. } => 3, _ => 2 };
    match e { y if x > 1 => 3, E::A(_) => 1, _ => 2 };
    match w { Open::A => 1, _ => 2 };
    match w { Open::A | Open::B(..) => 1, _ => 2 };
    match p { E::A(_) => 1, &E::B => 1, _ => 2 };
    use E::{A, B};
    match e { A(_) => 1, B => 3, _ => 2 };
    match e { _ if x > 1 => 1, _ => 2 }
}

pub fn errors(r: Result<u8, u8>, n: &Result<u8, u8>) {
    match r { Ok(_) => {} Err(_) => panic!("a") }
    match r { Ok(_) => {} Err(_) => { panic!(); } }
    match r { Ok(_) => {} Err(_e) => panic!("a") }
    match r { Ok(_) => {} Err(_e) => panic!("{_e}") }
    match r { Ok(_) => {} Err(e) => panic!("{e}") }
    match r { Ok(_) => {} Err(_) => unreachable!() }
    match n { Ok(_) => {} Err(_) => panic!("a") }
    match r { Ok(_) => {} Result::Err(_) => panic!("a") }
}

pub fn bound(s: S, r: &S, Own(z, ..): Own, S { a: q, b: _, .. }: S) {
    let S { a, b, .. } = s;
    let S { a, .. } = r;
    let S { a: _, b: (_, c), .. } = r;
    if let E::C { x, .. } = E::B {}
}

impl S {
    fn own(&self) {
        let Self { a, b, .. } = self;
    }
}
