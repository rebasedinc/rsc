fn a() {}
fn b() { c() }
fn d() { c(); }
fn e(a: u8) -> u8 { let b = a; }
fn f() {
    let b = a;
    b
}
fn g() { return a; }
fn h() {
    #[a]
    b()
}
fn i() { /* a */
}
fn a_function_with_a_long_name(a_parameter: AType, another: AnotherType) -> AResult { one_call() }
fn j<T>(a: T) -> T
where
    T: A,
{
    a
}
impl K {
    fn l() { m() }
}
trait N {
    fn o();
    fn p() { q() }
}
