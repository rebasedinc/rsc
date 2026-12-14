fn register() {
    self.actions.insert(
        TypeId::of::<T>(),
        Box::new(move |window, cx| {
            let renderer = build(cx);
            use_it(renderer, window)
        }),
    );
    self.actions
        .insert(id, Box::new(move |window| show(window)));
}
