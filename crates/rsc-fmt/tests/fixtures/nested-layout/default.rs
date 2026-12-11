fn camera() {
    let world_from_local = Affine3A::from_rotation_translation(
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
        Vec3::new(1.0, 0.5, -0.5),
    );
    let planes = [
        HalfSpace::new(Vec4::new(-0.9701, -0.2425, -0.0000, 0.7276)),
        HalfSpace::new(Vec4::new(-0.0000, 1.0000, -0.0000, 1.0000)),
    ];
    let flat = F::new(G::new(a), H::new(b));
    self.upsert_plugin_entry_state(
        TypeId::of::<T>(),
        PluginEntry {
            plugin: Box::new(plugin),
            enabled: true,
        },
        added_at_index,
    );
}
fn action() {
    IconButton::new(("breakpoint_indicator", row.0 as usize), icon)
        .icon_size(IconSize::XSmall)
        .size(ui::ButtonSize::None)
        .icon_color(color)
        .style(ButtonStyle::Transparent)
        .on_click(cx.listener({
            let breakpoint = breakpoint.clone();
            move |editor| editor.edit_at(breakpoint)
        }));
}
fn links() {
    let v = source
        .iter()
        .map(|x| Self::get(self, x))
        .map(|value| value as &dyn PartialReflect);
}
async fn chain() {
    let expected =
        IggyError::TopicIdNotFound(Identifier::default(), Identifier::default()).as_code();
    remote_fs
        .insert_tree("/project", json!({ ".git": {}, "file.txt": "content" }))
        .await;
    fs.insert_tree(path!("/current-project"), json!({ "test.rs": "" }))
        .await;
    let sink = timeout(duration, async {
        run();
        let result = evaluate();
        result
    })
    .await
    .expect("rejected bulk write should reach runtime error statistics");
    let name = unsafe { std::slice::from_raw_parts(name, name_len) };
    let task = cx.background_spawn({
        let snapshot = buffer.clone();
        async move { snapshot.innermost_enclosing_bracket_ranges(head..tail, None) }
    });
}
fn errors() {
    let cause = io::Error::new(io::ErrorKind::Other, "unsupported platform");
    Err(Error::Io(io::Error::new(
        io::ErrorKind::Other,
        "unsupported platform",
    )));
    match entry {
        Err(error) => result.errors.push(
            Error::from(error)
                .with_path(path)
                .with_line_number(line_number),
        ),
        Ok(x) => done(x),
    }
}
fn value() {
    HandleTemplate::Value(ArcMutexValue(Arc::new(Mutex::new(AssetOrHandle::Value(
        Some(value.into()),
    )))));
    store(ArcMutexValue(Arc::new(Mutex::new(Asset::from_path(Some(
        item,
    ))))));
    store(ArcMutexValue(Arc::new(Mutex::new(Asset::from_paths(
        Some(item),
    )))));
    HandleTemplate::from_pending_registry(AssetOrHandle::from_registered_asset_identifier(Some(
        item,
    )));
    store(
        AssetOrHandle::from_registered_metadata_and_serialized_content(Some(payload.bytes().len())),
    );
    store(
        AssetOrHandle::from_registered_metadata_and_serialized_contents(Some(
            payload.bytes().len(),
        )),
    );
}
fn prepare() {
    new(
        "layout",
        &Entries::with_indices(
            Stages::VERTEX,
            (
                first, // The next entry holds the joint transforms.
                second,
            ),
        ),
    );
    ctx.render_device().create_bind_group(
        None,
        &layouts.entries,
        &Entries::sequential((
            &a,
            &b,
            &c,
            BufferBinding {
                buffer: globals_buffer,
                size: None,
                offset: 0,
            },
        )),
    );
}
fn fields() {
    store(
        1, 2,    // width
        3333, // height
        4,    // depth
    );
    let options = (
        left, right, // bounds
        top, bottom,
    );
    fn nested() {
        if ready {
            uniform_buffer_sized(
                true,
                // This buffer holds a variable number of entries. Read the capacity from the
                // layout before writing the first entry.
                None,
            );
        }
    }
}
