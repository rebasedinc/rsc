fn install(app: &mut App) {
    app.get_world()
        .add_schedule(extract_schedule)
        .allow_ambiguous_resource::<MainWorld>()
        .add_systems(
            Render,
            (
                // Keep both systems in the same schedule.
                apply_extract_commands.in_set(RenderSystems::ExtractCommands),
                despawn_temporary_render_entities.in_set(RenderSystems::PostCleanup),
            ),
        );
    app.add_systems(
        PostUpdate,
        (
            transform_gizmo_drag.before(TransformSystems::Propagate),
            transform_gizmo_hover.after(TransformSystems::Propagate),
        ),
    );
    app.add_systems(
        PostUpdate,
        (
            draw_frustum_gizmos,
            draw_all_frustum_gizmos.run_if(|config: Res<GizmoConfigStore>| {
                config.config::<FrustumGizmoConfigGroup>().1.draw_all
            }),
        )
            .in_set(FrustumGizmoSystems)
            .after(VisibilitySystems::UpdateFrusta),
    );
}
fn inputs() {
    group.bench_with_input(
        BenchmarkId::new(bench_name, size),
        &size,
        |bencher, &size| {
            let f_base = f_base(size);
            bencher.iter_batched(
                f_base,
                |mut base| base.apply(black_box(&patch)),
                BatchSize::SmallInput,
            );
        },
    );
    run(x, |v| {
        log(v);
        finish(v)
    });
    let tuple = (
        buffer_slice.id(),
        buffer_slice.offset(),
        buffer_slice.size(),
    );
    let keep = (a,);
    let pair = (a, b);
    let nested = ((a,),);
    let projection = (3,).0;
    let records = (
        Box::new(key) as Box<dyn PartialReflect>,
        Box::new(value) as Box<dyn PartialReflect>,
    );
    consume((
        build_something_long_for_the_left_parameter(),
        build_something_long_for_the_right_parameter(),
    ));
}
impl Cache {
    fn build(&self) {
        let values = items
            .iter()
            .map(|v| match v {
                Some(x) => x,
                None => 0,
            })
            .collect::<Vec<_>>();
        let compiled_shader_module =
            (self.load_module)(&self.device, shader_source, &shader.validate_shader)?;
    }
}
fn outer() {
    if condition {
        QueryManyUniqueIter(QueryManyIter::new(
            world,
            query_state,
            entity_list,
            last_run,
            this_run,
        ));
        ptr.write(QueryIterationCursor::init(
            world,
            query_state,
            last_run,
            this_run,
        ));
        for slot in slots {
            slot.write(QueryIterationCursor::init_empty(
                world,
                query_state,
                last_run,
                this_run,
            ));
        }
        let ptr = array
            .as_mut_ptr()
            .cast::<QueryIterationCursor<'w, 's, D, F>>();
    }
}
fn call_layout() {
    bench(
        BenchmarkId::from_parameter(size),
        &size,
        |bencher, &size| {
            prepare(bencher);
            finish(size);
        },
    );
    batch(
        || (src.clone(), dst.clone()),
        |(src, mut dst)| {
            for entry in src {
                dst.push(entry);
            }
        },
        size,
    );
    let value = (
        {
            let item = read();
            record(item);
            item
        },
        true,
    );
    return Self::locate_orientation_entry::<LittleEndian>(&mut reader)
        .map(|(orient, offset)| (orient, offset, ExifEndian::Little));
}
fn nested_closures() {
    let _ = || move || 42;
    let _ = lookup(key).ok_or_else(|| make_error!("missing key"));
}
