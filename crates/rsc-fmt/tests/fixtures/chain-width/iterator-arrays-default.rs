fn append() {
    let foot = mesh.iter().chain(
        [
            name,
            left_ankle_joint_transform_position,
            right,
            center,
            end,
        ]
        .iter(),
    );
    let foot = mesh.iter().chain([name, left, right].iter());
}
