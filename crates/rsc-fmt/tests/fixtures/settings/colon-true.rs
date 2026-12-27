const A : u8 = 1;
static B : u8 = 1;
struct C<T : D, const E: usize> {
    a : T,
    b : u8,
}
fn f<'a : 'b, T : D + E, U>(self: G, a : u8, b : &'a T) -> H
where
    U : D,
    'a : 'b,
    for<'c> T : D<'c>,
{
    let a : u8 = 1;
    let c = C { a : 1, b };
    let d = |a : u8, b| a;
    let C { a: e, b } = c;
    'g: loop {}
}
trait I: J + K {
    type L: M;
    const N : u8;
    fn o(a : u8);
}
type P<T : D> = fn(a : u8, u16) -> Q<R: S>;
extern "C" {
    static T: u8;
    fn u(a : u8);
}
