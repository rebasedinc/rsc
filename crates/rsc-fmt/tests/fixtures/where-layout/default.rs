fn many<A, B, C>(
    first_parameter_with_a_long_name: A,
    second_parameter_with_a_long_name: B,
    third_parameter_with_a_long_name: C,
) where
    A: Copy,
    B: Clone,
    C: Debug,
{
    run();
}
fn result<A, B, C>(
    first_parameter_with_a_long_name: A,
    second_parameter_with_a_long_name: B,
    third_parameter_with_a_long_name: C,
) -> Output
where
    A: Copy,
    C: Debug,
{
    run()
}
fn short<T>(value: T)
where
    T: Copy,
{
    consume(value);
}
trait Work {
    fn wide<A, B, C>(
        first_parameter_with_a_long_name: A,
        second_parameter_with_a_long_name: B,
        third_parameter_with_a_long_name: C,
    ) where
        A: Copy,
        C: Debug;
}
