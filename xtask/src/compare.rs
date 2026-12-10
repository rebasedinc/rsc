//! Links the dev-only oracle to the component named by the pinned compiler installation.

use std::{ffi::OsString, fs, io::Read as _, path::Path, process::Stdio};

use crate::{command, step, wait};

pub(super) fn run(paths: &[OsString]) -> Result<(), String> {
    let mut query = command("rustc")?
        .args(["--print", "sysroot", "--print", "host-tuple"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    wait("locate the pinned compiler", &mut query)?;
    let mut location = String::new();
    query
        .stdout
        .take()
        .ok_or("missing compiler output")?
        .take(8192)
        .read_to_string(&mut location)
        .map_err(|e| e.to_string())?;
    let mut lines = location.lines();
    let root = Path::new(lines.next().ok_or("missing compiler installation path")?);
    let host = lines.next().ok_or("missing compiler host")?;
    let manifest = root.join("lib/rustlib").join(format!("manifest-rustc-dev-{host}"));
    let files = fs::read_to_string(manifest).map_err(|e| format!("reading the pinned rustc-dev manifest: {e}"))?;
    let mut candidates = files
        .lines()
        .filter_map(|line| line.strip_prefix("file:"))
        .filter(|name| name.contains("/librustc_literal_escaper-") && name.ends_with(".rmeta"));
    let library = candidates.next().ok_or("rustc-dev lacks the literal validator")?;
    if candidates.next().is_some() {
        return Err("rustc-dev lists multiple literal validators".into());
    }
    let mut flags = OsString::from("--extern=rustc_literal_escaper=");
    flags.push(root.join(library));
    flags.push("\x1f-Lnative=");
    flags.push(root.join("lib"));
    let mut cargo = command("cargo")?;
    cargo
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .args([
            "run",
            "--release",
            "--locked",
            "--manifest-path",
            "tools/lexer-oracle/Cargo.toml",
            "--",
        ])
        .args(paths);
    step("compare with the pinned compiler lexer", &mut cargo)
}
