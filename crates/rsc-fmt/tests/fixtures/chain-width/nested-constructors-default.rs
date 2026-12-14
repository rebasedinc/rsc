fn translation() {
    Transform::default().with_translation(Vec3::new(
        (x * 20) as f32,
        vertical_offset,
        (y * 20) as f32,
    ));
    Transform::default().with_translation(Vec3::new(x, y, z));
}
fn spawn() {
    commands.entity(view).insert((
        Shadow {
            field,
            active,
            texture: handle.clone(),
        },
        View {
            visible,
            layer,
            camera,
        },
    ));
    commands.entity(view).insert((View {
        visible,
        layer,
        camera,
    },));
}
