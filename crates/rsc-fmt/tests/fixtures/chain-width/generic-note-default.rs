fn build<
    // name
    const N: usize,
    /* mode */
    const M: usize,
>() {
}
pub trait Something<
    A,
    // some comment
    B,
    C,
>
{
    fn call(&self);
}
trait Another<A, /* note */ B, C> {
    fn call(&self);
}
