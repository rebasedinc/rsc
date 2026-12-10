fn f() {
    let values = input
        .iter()
        .filter_map(convert_value)
        .collect::<Vec<_>>()
        .into_iter()
        .enumerate();
    let a = Request::new(user_id)
        .with_timeout(seconds)
        .with_retries(retries)
        .send()?;
    let b = call(
        make_value(first, second, third)
            .first_method()
            .second_method()
            .last_method(),
        flag,
    );
    let c = source.long_single_method_name(a, b);
}
fn nested() {
    call(
        root.first_long_method_name()
            .second_long_method_name()
            .last_method_name(),
    );
    call(
        root.first_long_method_name()
            .second_long_method_name()
            .last_method_name(),
        flag,
    );
    call(
        flag,
        root.first_long_method_name()
            .second_long_method_name()
            .last_method_name(),
    );
    let v = root
        .first_long_method_name()
        .second_long_method_name()
        .last_method_name();
    root.first_long_method_name()
        .second_long_method_name()
        .last_method_name();
    let q = a
        .first_long_method_name()
        .second_long_method_name()
        .last_method_name();
    call(
        inner(
            first_argument_name,
            second_argument_name,
            third_argument_name,
            fourth_argument_name,
        ),
        flag,
    );
    outer(inner(
        first_argument_name,
        second_argument_name,
        third_argument_name,
        fourth_argument_name,
    ));
    let a = inner(
        first_argument_name,
        second_argument_name,
        third_argument_name,
        fourth_argument_name,
    );
}
fn containers() {
    let config = Self {
        depth_load_op: Default::default(),
        depth_texture_usages: TextureUsages::RENDER_ATTACHMENT.into(),
    };
    let value = map.next_value_seed(TypedReflectDeserializer::new_internal(
        value_registration,
        self.registry,
        self.processor.as_deref_mut(),
    ))?;
    for value in self.list.iter() {
        state.serialize_element(&TypedReflectSerializer::new_internal(
            value,
            self.registry,
            self.processor,
        ))?;
    }
    Ord::cmp(
        &(self.major, self.minor, self.patch, &self.pre),
        &(other.major, other.minor, other.patch, &other.pre),
    );
}
fn last_call() {
    cursor.ins().load(
        self.ty,
        self.flags,
        base,
        i32::try_from(self.offset).unwrap(),
    );
    self.0.initialize(
        func_ref,
        caller_vmctx,
        args,
        parameter_count,
        return_value_count,
    );
}
