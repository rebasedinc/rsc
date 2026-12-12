fn write() {
    if ready {
        match part {
            Part::WSLPrefix => {
                dest.extend_from_slice(env.wsl_prefix.as_ref().map(|s| s.as_bytes()).unwrap_or(b""))
            }
            Part::Path => dest.extend_from_slice(&values.path.0),
        }
    }
}
fn shell() {
    match kind {
        ShellKind::Elvish => cmd.args([
            "-c",
            &format!("cd {}; {} --printenv", quoted_directory, quoted_zed_path),
        ]),
        _ => fallback,
    }
}
