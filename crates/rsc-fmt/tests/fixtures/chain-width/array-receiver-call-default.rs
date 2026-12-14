fn run() {
    run_cmd(new_command("powershell.exe").args([
        "-NoProfile",
        "-Command",
        &compression_script_command,
    ]));
    run_cmd(new_command("tool").args(["one", "two", "three"]));
}
