fn run<F>()
where
    F: SystemParamFunction<
            Marker,
            In: FromInput<In>,
            Out: IntoResult<Out>,
            Param: ReadOnlySystemParam,
        >,
{
}
