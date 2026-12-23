//! A parameter that only the recursive call uses.
#![warn(clippy::only_used_in_recursion, clippy::self_only_used_in_recursion)]
#![allow(unused, unconditional_recursion)]
fn a01(a: usize, b: usize) -> usize { if a == 0 { 1 } else { a01(a - 1, b + 1) } }
async fn a02(a: usize, b: usize) -> usize { if a == 0 { 1 } else { Box::pin(a02(a - 1, b + 1)).await } }
fn a03(a: usize, b: usize) -> usize {
    macro_rules! show { () => { println!("{}", 1) } }
    show!();
    if a == 0 { 1 } else { a03(a - 1, b + 1) }
}
fn a04(a: usize, b: usize) -> usize { println!("{b}"); if a == 0 { 1 } else { a04(a - 1, b) } }
fn a05(a: usize, b: usize) -> usize { println!("{}", b); if a == 0 { 1 } else { a05(a - 1, b) } }
fn a06(a: usize, mut b: usize) -> usize { b = b + 1; b += 1; if a == 0 { 1 } else { a06(a - 1, b) } }
fn a07(a: usize, b: usize, c: usize) -> usize { if a == 0 { 1 } else { a07(a - 1, c, b) } }
fn a08(a: usize, b: usize, c: usize) -> usize { if a == 0 { c } else { a08(a - 1, c, b) } }
fn a09(a: usize, b: usize, _c: usize) -> usize { if a == 0 { 1 } else { a09(a - 1, 0, b) } }
fn a10(a: usize, b: &str) -> usize { if a == 0 { 1 } else { a10(a - 1, &b) } }
fn a11(a: usize, b: (u8, u8)) -> usize { if a == 0 { 1 } else { a11(a - 1, (b.0, b.1)) } }
fn a12(a: usize, b: (u8, u8)) -> usize { if a == 0 { 1 } else { a12(a - 1, b) } }
fn a13(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a13(a - 1, { b }) } }
fn a14(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a14(a - 1, if a > 1 { b } else { 1 }) } }
fn a15(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a15(a - 1, match a { _ => b }) } }
fn a16(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a16(a - 1, match a { 1 => 2, _ => b }) } }
fn a17(a: usize, b: u8) -> usize { b; if a == 0 { 1 } else { a17(a - 1, b) } }
fn a18(a: usize, b: u8) -> usize { let c = b; if a == 0 { 1 } else { a18(a - 1, b) } }
fn a19(a: usize, b: u8) -> usize { let _ = b; if a == 0 { 1 } else { a19(a - 1, b) } }
fn a20(a: usize, b: u8) -> usize { _ = b; if a == 0 { 1 } else { a20(a - 1, b) } }
fn a21(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a21(a - 1, -(b as i8) as u8) } }
fn a22(a: usize, b: bool) -> usize { if a == 0 { 1 } else { a22(a - 1, !b) } }
fn a23(a: usize, b: bool) -> usize { if a == 0 { 1 } else { a23(a - 1, !(b && a > 2)) } }
fn a24(a: usize, b: String) -> usize { if a == 0 { 1 } else { a24(a - 1, b + "x") } }
fn a25(a: usize, b: u8) -> usize { let f = |x: u8| x + b; if a == 0 { 1 } else { a25(a - 1, b) } }
fn a26(a: usize, b: u8) -> usize { let a26 = |x: usize, y: u8| x; if a == 0 { 1 } else { a26(a - 1, b) } }
fn a27(a: usize, b: u8) -> usize { fn inner(b: u8, c: u8) -> u8 { if b == 0 { 0 } else { inner(b - 1, c) } } if a == 0 { 1 } else { a27(a - 1, b) } }
fn a28(a: usize, b: u8) -> usize { if a == 0 { return 1; } return a28(a - 1, b); }
fn a29(a: usize, b: u8) -> Option<usize> { if a == 0 { return None; } a29(a - 1, b)?; Some(1) }
fn a30<T>(a: usize, b: T) -> usize { if a == 0 { 1 } else { a30::<T>(a - 1, b) } }
fn a31(a: usize, r#type: u8) -> usize { if a == 0 { 1 } else { a31(a - 1, r#type) } }
fn a32(a: usize, b: u8) -> usize { let _b = 1; if a == 0 { 1 } else { a32(a - 1, b) } }
fn a33(a: usize, b: u8) -> usize { let b = b; if a == 0 { 1 } else { a33(a - 1, b) } }
fn a34(a: usize, b: u8) -> usize { if a == 0 { 1 } else { self::a34(a - 1, b) } }
fn a35(a: usize, b: u8) -> usize { if a == 0 { 1 } else { crate::a35(a - 1, b) } }
fn a36(a: usize, b: &mut u8) -> usize { *b = 1; if a == 0 { 1 } else { a36(a - 1, b) } }
fn a37(a: usize, (b, c): (u8, u8)) -> usize { if a == 0 { 1 } else { a37(a - 1, (b, c)) } }
fn a38(a: usize, b @ _: u8) -> usize { if a == 0 { 1 } else { a38(a - 1, b) } }
fn a39(a: usize, ref b: u8) -> usize { if a == 0 { 1 } else { a39(a - 1, *b) } }
fn a40(a: usize, b: u8) -> usize { loop { if a == 0 { break 1 } else { break a40(a - 1, b) } } }
fn a41(a: usize, b: u8) -> usize { if a > 1 { b; } if a == 0 { 1 } else { a41(a - 1, b) } }
fn a42(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a42(a - 1, 'x: { b }) } }
fn a43(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a43(a - 1, unsafe { b }) } }
fn a44(a: usize, b: [u8; 2]) -> usize { if a == 0 { 1 } else { a44(a - 1, [b[0], 1]) } }
fn a45(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a45(a - 1, (b)) } }
fn a46(a: usize, b: u8) -> usize { if a == 0 { 1 } else { a46(a - 1, b + 1 * 2 - 3) } }
fn a47(a: usize, b: f64) -> usize { if a == 0 { 1 } else { a47(a - 1, b * 2.0) } }
fn a48(a: usize, b: char) -> usize { if a == 0 { 1 } else { a48(a - 1, (b as u8 + 1) as char) } }
fn a49(a: usize, b: std::num::Wrapping<u8>) -> usize { if a == 0 { 1 } else { a49(a - 1, b + b) } }

#[derive(Clone, Copy)]
struct S { x: u8, y: (u8, u8) }
struct T(u8);
struct G<X>(X);
impl S {
    fn b01(&self, a: usize) -> usize { if a == 0 { 1 } else { self.b01(a - 1) } }
    fn b02(self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { self.b02(a - 1, b) } }
    fn b03(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { Self::b03(self, a - 1, b) } }
    fn b04(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { S::b04(self, a - 1, b) } }
    fn b05(self, a: usize) -> usize { if a == 0 { 1 } else { Self::b05(self, self.x as usize) } }
    fn b06(&self, a: usize) -> usize { if a == 0 { 1 } else { Self::b06(self, self.x as usize) } }
    fn b07(&self, a: usize, b: S) -> usize { if a == 0 { 1 } else { b.b07(a - 1, *self) } }
    fn b08(a: usize, b: S) -> usize { if a == 0 { 1 } else { Self::b08(b.x as usize, b) } }
    fn b09(a: usize, b: S) -> usize { if a == 0 { 1 } else { Self::b09(b.y.0 as usize + a, b) } }
    fn b10(self: Box<Self>, a: usize) -> usize { if a == 0 { 1 } else { self.b10(a - 1) } }
    fn b11<A>(&self, a: usize, b: A) -> usize { if a == 0 { 1 } else { self.b11(a - 1, b) } }
}
impl T {
    fn c01(&self, a: usize, b: T) -> usize { if a == 0 { 1 } else { self.c01(b.0 as usize, b) } }
}
impl<X> G<X> {
    fn c02(&self, a: usize, b: X) -> usize { if a == 0 { 1 } else { self.c02(a - 1, b) } }
}
trait A {
    fn d01(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { self.d01(a - 1, b) } }
    fn d02(&self, a: usize, b: u8) -> usize where Self: Sized { if a == 0 { 1 } else { Self::d02(self, a - 1, b) } }
    fn d03(&self, a: usize, b: impl Fn()) -> usize where Self: Sized { if a == 0 { 1 } else { self.d03(a - 1, b) } }
    fn d04<Y>(&self, a: usize, b: Y) -> usize where Self: Sized { if a == 0 { 1 } else { self.d04(a - 1, b) } }
    fn d05(a: usize, b: u8) -> usize where Self: Sized { if a == 0 { 1 } else { Self::d05(a - 1, b) } }
    fn d06(&self, a: usize, b: u8) -> usize;
    fn d07(&self, a: usize, b: u8) -> usize;
    fn d08(a: usize, b: u8) -> usize;
}
impl A for S {
    fn d06(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { self.d06(a - 1, b) } }
    fn d07(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { Self::d07(self, a - 1, b) } }
    fn d08(a: usize, b: u8) -> usize { if a == 0 { 1 } else { Self::d08(a - 1, b) } }
}
impl A for T {
    fn d06(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { self.d06(a - 1, b) } }
    fn d07(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { S { x: 0, y: (0, 0) }.d07(a - 1, b) } }
    fn d08(a: usize, b: u8) -> usize { if a == 0 { 1 } else { S::d08(a - 1, b) } }
}
impl T {
    fn d06(&self, a: usize, b: u8) -> usize { b as usize }
}
impl<X> A for G<X> {
    fn d06(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { self.d06(a - 1, b) } }
    fn d07(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { Self::d07(self, a - 1, b) } }
    fn d08(a: usize, b: u8) -> usize { if a == 0 { 1 } else { Self::d08(a - 1, b) } }
}
trait B<X> {
    fn e01(&self, a: usize, b: X) -> usize { if a == 0 { 1 } else { self.e01(a - 1, b) } }
    fn e02(&self, a: usize, b: X) -> usize;
}
impl B<u8> for S {
    fn e02(&self, a: usize, b: u8) -> usize { if a == 0 { 1 } else { self.e02(a - 1, b) } }
}
impl B<u16> for S {
    fn e02(&self, a: usize, b: u16) -> usize { if a == 0 { 1 } else { self.e02(a - 1, 1u8) } }
}
mod m {
    pub fn f01(a: usize, b: u8) -> usize { if a == 0 { 1 } else { super::m::f01(a - 1, b) } }
}
#[derive(Clone, Copy)] pub struct Z(u8);
impl std::ops::Mul<Z> for Z { type Output = Z; fn mul(self, rhs: Z) -> Z { Z(self.0 * rhs.0) } }
impl std::ops::Mul<&Z> for Z { type Output = Z; fn mul(self, rhs: &Z) -> Z { self.mul(*rhs) } }
