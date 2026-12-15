fn paths() {
    run_cmd(new_command("powershell.exe").args([
        "-NoProfile",
        "-Command",
        &compressed_folder_path,
    ]))
    .await?;
    run_cmd(new_command("powershell.exe").args(["-NoProfile", "-Command", &compressed_folder_path]))
        .await?
}
fn options() {
    if requested {
        if ready {
            create_client("server").options([
                "-NoProfile",
                "-Command",
                &compressed_folder_path_to_send,
            ])?;
            run_cmd(new_command("powershell.exe").args(&[
                "-NoProfile",
                "-Command",
                &recovered_path,
            ]));
        }
    }
}
fn factory() {
    Task::ready(Some(cx.new(|cx| {
        Self::new(self.workspace.clone(), model, window, cx, None)
    })))
}
