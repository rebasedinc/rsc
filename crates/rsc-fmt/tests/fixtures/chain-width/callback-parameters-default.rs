fn diff() {
    diff_internal(&input, &mut |old_byte_range,
                                new_byte_range,
                                old_rows,
                                new_rows| {
        act();
        finish();
    });
}
fn wrap() {
    inst.func_wrap(
        "f3",
        move |mut application_caller: wasmtime::StoreContextMut<'_, T>,
              (arg0, arg1): (u32, u32)| {
            act();
            finish();
        },
    );
}
fn alert() {
    outer(
        parent.finish(|arg| arg.report("The selected workspace cannot be opened at this point.")),
    );
}
