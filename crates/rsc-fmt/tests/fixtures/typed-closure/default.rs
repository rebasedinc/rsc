fn make() {
    let f0 = Func::wrap(&mut store, |_caller: Caller<()>| -> u32 { 0x1234 });
    let g = || -> u32 { value };
    let h = || -> u32 { call(value) };
    let i = || -> u32 {
        let n = compute();
        n
    };
    let j = || -> u32 { 42 };
    let k = || -> u32 {
        /* keep */
        42
    };
    let longer = || -> u32 {
        a_really_long_function_for_testing_with_a_real_input_and_a_result(first_value, second_value)
    };
}
fn closures() {
    register("short", move |a: Short, b: SomeType| {
        take(a, b);
    });
    register(
        "first-long",
        move |mut caller: wasmtime::StoreContextMut<'_, T>,
              (arg0,): (wasmtime::component::__internal::Vec<u32>,)| {
            take(caller, arg0);
            finish();
        },
    );
    register(
        "wide-tuple",
        move |mut caller: wasmtime::StoreContextMut<'_, T>,
              (arg0, arg1): (
            wasmtime::component::__internal::Vec<u32>,
            wasmtime::component::__internal::Vec<u32>,
        )| {
            take(caller, arg0, arg1);
            finish();
        },
    );
    let closure = move |left: ReallyLongTypeNameForTheFirstParameter,
                        right: ReallyLongTypeNameForTheSecondParameter| {
        done(left, right);
    };
}
pub fn result() -> u8 {
    let one = |x: u8| x + 1;
    let pair = |x: u8, (y,): (u8,)| x + y;
    one(4) + pair(2, (3,))
}
fn observe() {
    render_app.world_mut().add_observer(
        |event: On<Add, (RenderComponent, RenderComponentExtra)>, mut commands: Commands| {
            commands.record(event);
            commands.finish();
        },
    );
}
