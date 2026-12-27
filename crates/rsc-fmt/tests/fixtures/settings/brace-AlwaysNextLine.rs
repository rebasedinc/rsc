fn a()
{
    b();
}
fn c<T>(a: T)
where
    T: A,
{
    b();
}
fn d(a_parameter: AType, another_parameter: AnotherType, a_third_parameter: AThirdType) -> E
{
    b();
}
struct F
{
    a: u8,
}
struct G<T>
where
    T: A,
{
    a: T,
}
struct H;
enum I
{
    J,
}
enum K<T>
where
    T: A,
{
    J(T),
}
union L
{
    a: u8,
}
impl M
{
    fn n()
    {
        o()
    }
}
impl<T> P for Q<T>
where
    T: A,
{
    fn n()
    {
        o()
    }
}
trait R: S
{
    fn n()
    {
        o()
    }
}
trait T where
    U: A,
{
    fn n();
}
mod v
{
    fn n() {}
}
extern "C" {
    fn n();
}
fn w() {}
impl X {}
