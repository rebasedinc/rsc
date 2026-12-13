//! Check lexical and parser decisions with the pinned compiler and native markers with stock drivers.

use std::{ffi::OsString, fs, io::Read, path::Path, process::Stdio};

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
    step("compare with the pinned compiler", &mut cargo)
}

/// Check both native namespaces. A driver that skips Clippy would also accept the control case.
pub(super) fn lint(channel: &str) -> Result<(), String> {
    let compiler = |tool| {
        let mut command = crate::command_on(channel, tool);
        // Rust 1.78 predates stable --check-cfg.
        if channel != "1.78.0" {
            command.arg("--check-cfg=cfg(clippy_control)");
        }
        command
            .env_remove("CLIPPY_ARGS")
            .env("CLIPPY_CONF_DIR", "crates/rsc-lint/tests/fixtures/stock")
            .env_remove("CARGO_PRIMARY_PACKAGE")
            .args([
                "--edition=2021",
                "--crate-type=lib",
                "--emit=metadata=-",
                "-Dwarnings",
                "crates/rsc-lint/tests/fixtures/stock/suppressions.rs",
            ])
            .stdout(Stdio::null());
        command
    };
    step(&format!("{channel} rustc native expectations"), &mut compiler("rustc"))?;
    let mut clippy = compiler("clippy-driver");
    step(&format!("{channel} Clippy native expectations"), &mut clippy)?;

    let label = format!("{channel} Clippy control");
    let mut child = clippy
        .args([
            "--cfg",
            "clippy_control",
            "-Dclippy::eq_op",
            "-Dclippy::identity_op",
            "-Dclippy::disallowed_names",
            "--error-format=json",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{label}: {e}"))?;
    let stderr = child.stderr.take().ok_or("missing Clippy diagnostics")?;
    let (status, diagnostics) = capture(&label, &mut child, stderr, 16_384)?;
    // Each expected expression occurs once. The first occurrence of the configured name is its binding.
    let source = include_str!("../../crates/rsc-lint/tests/fixtures/stock/suppressions.rs");
    let controls = [
        ("clippy::disallowed_names", "configuration_probe"),
        ("clippy::eq_op", "configuration_probe == configuration_probe"),
        ("clippy::identity_op", "configuration_probe + 0"),
    ];
    // rustc emits one JSON object per diagnostic. Inspect the primary span before source text and suggestions.
    if status.code() != Some(1) || diagnostics.matches(r#""code":""#).count() != controls.len() {
        return Err(format!(
            "{label}: expected three Clippy errors, received {status}\n{diagnostics}"
        ));
    }
    for (rule, text) in controls {
        let start = source
            .find(text)
            .ok_or_else(|| format!("{label}: missing control {text}"))?;
        let code = format!(r#""code":"{rule}""#);
        let range = format!(r#""byte_start":{start},"byte_end":{},"#, start + text.len());
        if !diagnostics.lines().any(|line| {
            line.contains(&code)
                && line
                    .split_once(r#""spans":["#)
                    .and_then(|(_, spans)| spans.split_once(r#""text":["#))
                    .is_some_and(|(span, _)| span.contains(&range) && span.contains(r#""is_primary":true"#))
        }) {
            return Err(format!("{label}: expected {rule} at {text}\n{diagnostics}"));
        }
    }
    eprintln!("{label} matched all three primary ranges");
    Ok(())
}

/// Drain the pipe while the existing child deadline runs. Closing a full pipe bounds excess output.
pub(super) fn capture(
    label: &str,
    child: &mut std::process::Child,
    pipe: impl Read + Send,
    limit: u64,
) -> Result<(std::process::ExitStatus, String), String> {
    let mut output = String::new();
    let status = std::thread::scope(|scope| {
        let reader = scope.spawn(|| pipe.take(limit).read_to_string(&mut output));
        let status = crate::exit_status(label, child)?;
        reader
            .join()
            .map_err(|_| "Clippy diagnostic reader failed")?
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(status)
    })?;
    if output.len() as u64 == limit {
        return Err(format!("{label}: output reached the {limit} byte limit"));
    }
    Ok((status, output))
}
