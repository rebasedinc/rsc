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
fn last_argument() {
    ast.generics
        .make_where_clause()
        .predicates
        .push(parse_quote! { Self: #SendSync + Send + Sync + 'static });
    let result = storage
        .read_all(&mut bytes)
        .await
        .map_err(|error| ReadError::Io {
            source: error,
            path: path.to_path_buf(),
            operation: Operation::Open,
        });
}
fn scalar_arguments() {
    self.register_resource(
        Diagnostic::new(Self::ENTITY_COUNT).with_max_history_length(self.max_history_length),
    );
    let active_resource_writer =
        provider.clients[client_id].get_writer(camera_count, &render_device, &render_queue);
}
fn group_layout() {
    let resolved_resource_pipeline_for_the_requested_descriptor = pipeline.variants.specialize(
        &cache,
        &Key {
            first: first_render_input,
            second: second_render_input,
        },
    );
    let resolved_render_pipeline_for_the_current_frame =
        pipeline.variants.specialize(&cache, |value| Key {
            first: value,
            second: second_render_input,
        });
}
fn texture_binding() {
    texture_2d(TextureSampleType::Float { filterable: true })
        .count(NonZero::<u32>::new(MAX_TEXTURE_COUNT as u32).unwrap());
}
fn receivers() {
    Err(
        "the operation requires a valid token with permission to read the user account".to_string(),
    );
    Err(
        "the operation requires a valid token with permission to read the user account."
            .to_string(),
    );
    Err(
        "the operation requires a valid token with permission to read the user account"
            .as_bytes()
            .to_vec(),
    );
    if limit {
        if exceeded {
            return Err(
                ConcurrencyLimitError::new("too many connections for the current account").into(),
            );
            return Err(ConcurrencyLimitError::new(
                "too many connections for the current account.",
            )
            .into());
            return Err(PoolConcurrencyLimitError::new(
                usize::try_from(self.stack_limit).unwrap(),
                "fibers",
            )
            .into());
        }
    }
}
fn curves() {
    let previous_curve_for_this_layer =
        CubicBezier::new([[vec2(0.0, 0.0), vec2(0.0, 1.0), vec2(1.0, 0.0)]]).unwrap();
    let previous_curve_for_this_layer = CubicBezier::new([[
        vec2(0.0, 0.0),
        vec2(0.0, 1.0),
        vec2(1.0, 0.0),
        vec2(1.0, 1.0),
    ]])
    .to_curve()
    .unwrap();
}
