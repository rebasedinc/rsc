//! Branch rules: an effect, a comment, a coercion or a constant pattern decides the report.
#![warn(clippy::blocks_in_conditions, clippy::collapsible_if, clippy::if_same_then_else, clippy::ifs_same_cond)]
#![warn(clippy::manual_find, clippy::manual_map, clippy::needless_ifs, clippy::needless_match)]
#![warn(clippy::needless_return_with_question_mark, clippy::redundant_guards, clippy::single_match)]
#![allow(unused, irrefutable_let_patterns)]
fn cost() -> u32 { 1 }
pub trait Shape {}
impl Shape for u8 {}
fn a01(a: u8) { if { return } {} cost(); }
fn a02(a: u8) { if { if a == 1 { return } else { true } } {} cost(); }
fn a03(a: u8) -> u8 { if { let b = a; b == 1 } { 1 } else { 2 } }
fn a04(a: u8) -> u8 { if { a == 1 } { 1 } else { 2 } }
fn b01(a: bool, b: bool) { if a { if b { cost(); } } }
fn b02(a: bool, b: bool) { if a { cost(); if b { cost(); } } }
fn b03(a: bool, b: bool) { if a { if b { cost(); } else { cost(); } } }
fn b04(a: bool, b: bool) {
    if a {
        // Why the second condition matters.
        if b {
            cost();
        }
    }
}
fn c01(a: bool) { if a { cost(); } else { cost(); } }
fn c02(a: bool) { if a {} else {} }
fn c03(a: bool) -> u8 { if a { todo!() } else { todo!() } }
fn c04(o: Option<u8>) -> u8 { if let Some(0) = o { 0 } else { 0 } }
fn c05(a: bool) {
    if a {
        // One reason.
        cost();
    } else {
        // Another reason.
        cost();
    }
}
fn d01() { if cost() == 4 { cost(); } else if cost() == 4 { cost(); cost(); } }
fn d02(a: u8) { if a == 4 { cost(); } else if a == 4 { cost(); cost(); } }
fn e01(v: Vec<u8>) -> Option<u8> { for x in v { if x == 1 { return Some(x); } } None }
fn e02(v: Vec<Option<u8>>) -> Option<u8> { for x in v { if x? == 1 { return x; } } None }
fn e03(v: Vec<Option<u8>>) -> Option<Option<u8>> { for x in v { if x? == 1 { return Some(x); } } None }
fn e04(v: &[u8]) -> Option<u8> { for &x in v { if x == 1 { return Some(x); } } None }
fn f01(o: Option<u8>) -> Option<u8> { match o { Some(x) => Some(x + 1), None => None } }
fn f02(o: Option<u8>) -> Option<Result<Box<dyn Shape>, ()>> { match o { Some(x) => Some(Ok(Box::new(x))), None => None } }
fn f03(o: Option<&'static [u8; 2]>) -> Option<Box<&'static [u8]>> { match o { Some(x) => Some(Box::new(x)), None => None } }
fn f04(o: Option<u8>) -> Option<u8> { if let Some(x) = o { Some(cost() as u8 + x) } else { None } }
fn f05(o: Option<u8>) -> Option<u8> { match o { Some(x) => { if x == 1 { return None; } Some(x + 1) } None => None } }
fn g01(a: bool) { if a {} cost(); }
fn g02() { if cost() == 1 {} cost(); }
fn g03(a: bool) { if a { /* later */ } cost(); }
fn g04(a: bool) { if a { #[cfg(any())] cost(); } cost(); if let true = a {} cost(); }
fn h01(o: Option<u8>) -> Option<u8> { match o { Some(x) => Some(x), None => None } }
fn h02<'a>(o: Option<&'a u8>) -> Option<&'a dyn Shape> { match o { Some(x) => Some(x), None => None } }
fn h03(o: Result<u8, u8>) -> Result<u8, u16> { match o { Ok(x) => Ok(x), Err(e) => Err(e.into()) } }
fn h04(a: u8) -> u8 { match a { 1 => 1, 2 => 2, x => x } }
fn i01(a: bool) -> Result<(), ()> { if a { return Err(())?; } Ok(()) }
fn i02(a: bool) -> Result<(), ()> { if a { return Err(())?; } cost(); Ok(()) }
fn i03(a: bool) -> Result<u8, ()> { let x = if a { return Err(())?; } else { 1 }; Ok(x) }
fn i04(a: bool) -> Result<(), ()> { if !a { Ok(()) } else { return Err(())?; } }
fn j01(o: Option<u8>) { match o { Some(y) if y == 0 => { cost(); } _ => {} } }
fn j02(o: Option<u8>, z: u8) { match o { Some(y) if y == z => { cost(); } _ => {} } }
fn k01(o: Option<u8>) { match o { Some(y) => { cost(); } _ => {} } }
fn k02(o: Option<u8>) { match o { Some(y) => { cost(); } _ => { /* nothing */ } } }
fn k03(o: Option<u8>) { match o { Some(y) => { cost(); } None => { cost(); } } }
fn l01(a: u8) -> u8 {
    if a == 1 {
        // One reason.
        return 1;
    } else if a == 2 {
        return 1;
    }
    2
}
fn l02(a: u8) -> u8 { if a == 1 { return 1; } else if a == 2 { return 1; } 2 }
fn l03(a: u8) -> u8 { if a == 1 { return 1; /* one */ } else if a == 2 { return 1; /* one */ } 2 }
fn l04(a: u8) -> u8 { if a == 1 { /* one */ return 1 } else { /* two */ return 1 } }
fn l05(a: u8, b: bool) -> u8 { if a == 1 { if b { return 1; } else { cost(); } } else { if b { return 1 } else { cost(); } } 2 }
