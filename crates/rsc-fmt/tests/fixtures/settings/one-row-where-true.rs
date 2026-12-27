fn a<T>(b: T) -> T
where T: C {
    b
}
struct D<T>
where T: C
{
    b: T,
}
struct E<T>(T)
where T: C;
enum F<T>
where T: C
{
    G(T),
}
impl<T> H for I<T>
where T: C
{
    fn j() {
        k()
    }
}
impl<T> I<T>
where
    T: C,
    L: M,
{
}
trait N<T>
where T: C
{
    fn o();
}
fn p<T>(a_parameter: AType, another_parameter: AnotherType, a_third_parameter: T) -> AResult
where T: C {
    q
}
