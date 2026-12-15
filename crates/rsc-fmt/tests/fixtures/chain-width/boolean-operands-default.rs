fn f0() {
    if yanked.is_yanked()
        && !self
            .allowed_yanks
            .contains(&filename.name, &filename.version)
    {
        return;
    }
}
fn f1() {
    let result = ok
        || !self
            .allowed_yanks
            .contains(&filename.name, &filename.version);
}
fn f2() {
    if mode == Mode::Visual
        && !matches!(
            motion,
            Motion::EndOfLine {
                display_lines: false
            } | Motion::NextLine { goal: None }
        )
    {
        return;
    }
}
fn f3() {
    if credentials
        != Some(Credentials {
            user_id: user_id.to_proto(),
            access_token: token.into(),
        })
    {
        return;
    }
}
fn f4() {
    let flags = BufferUsages::COPY_DST
        | (if uniform {
            BufferUsages::UNIFORM
        } else {
            BufferUsages::STORAGE
        });
}
fn f5() {
    let flags = first | (if uniform { a } else { b });
}
