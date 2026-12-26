//! Trait and type rules: a user type with a standard name must not give a report.
#![warn(clippy::borrowed_box, clippy::default_constructed_unit_structs, clippy::derive_ord_xor_partial_ord)]
#![warn(clippy::field_reassign_with_default, clippy::io_other_error, clippy::iter_next_loop)]
#![warn(clippy::non_canonical_partial_ord_impl, clippy::partialeq_to_none, clippy::redundant_allocation)]
#![allow(unused)]
use std::{any::Any, cmp::Ordering, path::Path, rc::Rc};
pub struct A1<'a> { a: &'a Box<dyn Any>, b: &'a Box<dyn Any + Send>, c: &'a Box<u8>, d: &'a mut Box<u8> }
fn a01(a: &Box<dyn Any>, b: &Box<u8>, c: &Box<[u8]>) {}
struct B1;
impl B1 { fn default() -> Self { B1 } }
#[derive(Default)] struct B2;
#[derive(Default)] struct B3(u8);
#[derive(Default)] struct B4 { a: u8, b: u8 }
trait Default2 { fn default() -> Self; }
struct B5;
impl Default2 for B5 { fn default() -> Self { B5 } }
fn b01() { let _ = B1::default(); let _ = B2::default(); let _ = B3::default(); let _ = B5::default(); }
mod own { pub trait Ord {} pub trait PartialOrd {} }
#[derive(PartialEq, Eq, PartialOrd)] struct C1;
impl own::Ord for C1 {}
#[derive(PartialEq, Eq, PartialOrd)] struct C2;
impl Ord for C2 { fn cmp(&self, _: &Self) -> Ordering { Ordering::Equal } }
#[derive(PartialEq, Eq)] struct C3(u8);
impl Ord for C3 { fn cmp(&self, o: &Self) -> Ordering { self.0.cmp(&o.0) } }
impl PartialOrd for C3 { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { self.0.partial_cmp(&o.0) } }
#[derive(PartialEq, Eq)] struct C4<A>(A);
impl<A: Ord> Ord for C4<A> { fn cmp(&self, _: &Self) -> Ordering { Ordering::Equal } }
impl<A: Ord + PartialOrd> PartialOrd for C4<A> { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
#[derive(PartialEq, Eq)] struct C5<A>(A);
impl<A: Ord> PartialOrd for C5<A> { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { self.0.partial_cmp(&o.0) } }
#[derive(PartialEq, Eq)] struct C6(u8);
impl C6 { fn cmp(a: &Self, b: &Self) -> Ordering { a.0.cmp(&b.0) } }
impl Ord for C6 { fn cmp(&self, o: &Self) -> Ordering { C6::cmp(self, o) } }
impl PartialOrd for C6 { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
fn d01() { let mut a = B4::default(); a.a = 1; }
fn d02() { let mut a = B4::default(); a.a = a.b; }
fn d03() { let mut a: B4 = Default::default(); a.a = 1; a.b = 2; }
fn d04(n: &str) { let mut a = B4::default(); a.a = n.len() as u8; let c = || a.b; }
fn d05() { let mut a = B4::default(); a.b = (|| a.a)(); }
struct E1;
impl E1 { fn next(&self) -> Option<u8> { None } }
fn e01(a: E1) { for _x in a.next() {} }
fn e02(a: &[u8]) { for _x in a.iter().next() {} }
fn f01(e: std::fmt::Error) -> std::io::Error { std::io::Error::new(std::io::ErrorKind::Other, e) }
enum Kind { Other }
struct Error2;
impl Error2 { fn new(_: Kind, _: u8) -> Self { Error2 } }
fn f02() -> Error2 { Error2::new(Kind::Other, 1) }
struct G1;
impl PartialEq<Option<()>> for G1 { fn eq(&self, _: &Option<()>) -> bool { true } }
fn g01(a: G1, b: Option<u8>) -> bool { a == None && b == None }
struct H1 { a: Box<Box<dyn Any>>, b: Box<Box<str>>, c: Box<Box<[u8]>>, d: Box<Box<Path>>, e: Box<Box<u8>>, f: Rc<Box<u8>> }
fn h01(a: Box<Box<u8>>, b: Rc<Rc<u8>>, c: Box<&u8>, d: Rc<Vec<u8>>, e: Box<Box<dyn Any>>) {}
#[derive(PartialEq, Eq, PartialOrd)] struct Z1;
#[allow(clippy::derive_ord_xor_partial_ord)] impl Ord for Z1 { fn cmp(&self, _: &Self) -> Ordering { Ordering::Equal } }
#[allow(clippy::derive_ord_xor_partial_ord)] #[derive(PartialEq, Eq, PartialOrd)] struct Z2;
impl Ord for Z2 { fn cmp(&self, _: &Self) -> Ordering { Ordering::Equal } }
