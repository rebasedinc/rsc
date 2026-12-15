fn register() {
    register(|_: Option<Func>, _: Option<Func>, _: Option<Func>| -> f64 {
        loop {}
    });
    register(
        |_: Option<Func>, _: Option<Func>, _: Option<Func>, _: Option<Func>| -> f64 { loop {} },
    );
    register(
        |_: Option<Func>,
         _: Option<Func>,
         _: Option<Func>,
         _: Option<Func>,
         _: Option<Func>|
         -> f64 { loop {} },
    );
}
