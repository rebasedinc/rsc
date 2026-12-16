fn spawn() {
    let thread = thread::Builder::new()
        .stack_size(stack.0)
        .spawn_unchecked({
            let state = state.clone();
            let func = IgnoreSendSync(func);
            move || run(state, func)
        })?;
}
