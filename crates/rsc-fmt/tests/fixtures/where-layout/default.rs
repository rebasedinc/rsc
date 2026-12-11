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
mod bindings {
    impl<H: ?Sized, T> HostWithStore<T> for H where H: wasmtime::component::HasData {}
    impl<T> Host for Store<T> where
        T: runtime::component::HostWithAdditionalConfigurationAndCallbackSupport
    {
    }
    impl<T> Host for Store<T>
    where
        T: First,
        T: Second,
    {
    }
    impl<T> Host for Store<T>
    where
        T: First,
    {
        /* keep */
    }
}
trait View {
    type Item<'a>
        = &'a Self
    where
        Self: 'a;
}
type Response<T> // response
    // concrete type
    = Result<T, Error>
where
    T: Send, // worker
    T: Sync;
fn combine<D, T>()
where
    D: component::first::HostWithStore<T>
        + component::second::HostWithStore<T>
        + component::third::HostWithStore<T>
        + Send,
    for<'a> D::Data<'a>:
        component::first::Host + component::second::Host + component::third::Host + Send,
    T: Send,
{
}
