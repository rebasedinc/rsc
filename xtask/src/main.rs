//! Contributor commands for the rsc workspace.

mod catalog;
mod compare;
mod fuzz;
mod stability;
mod unicode;

use std::{
    env,
    ffi::OsString,
    fs::{File, TryLockError},
    io,
    process::{Child, Command, ExitCode, ExitStatus},
    thread,
    time::{Duration, Instant},
};

const USAGE: &str = "Usage: cargo xtask fix [Cargo options]\n       cargo xtask test [Cargo options]\n       cargo xtask gate [--check]\n       cargo xtask compare-lint [--pinned | --record | clippy::RULE...]\n       cargo xtask compare-lint --feature-corpus DIRECTORY [--targets DIRECTORY]\n       cargo xtask lint-catalog [--write | --compare PREVIOUS CANDIDATE [OLD_SOURCE NEW_SOURCE]]\n       cargo xtask compare PATH...\n       cargo xtask compare-fmt --manifest FILE [--capture DIRECTORY | --replay]\n       cargo xtask compare-fmt --manifest FILE --review CHANNEL DIRECTORY\n       cargo xtask compare-fmt --manifest FILE --against FILE\n       cargo xtask compare-parse EDITION PATH... | --manifest FILE\n       cargo xtask fuzz [lexer|parser|reparse|formatter|lint_rules|lint_config|lint_catalog|lint] --build | --runs COUNT --seed SEED\n       cargo xtask std-stability\n       cargo xtask unicode UCD_DIRECTORY";
const TOOLCHAIN: &str = include_str!("../../rust-toolchain.toml");
const STANDALONE: [&str; 2] = ["tools/lexer-oracle/Cargo.toml", "fuzz/Cargo.toml"];
const STEP_LIMIT: Duration = Duration::from_secs(600);

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[OsString]) -> Result<(), String> {
    let Some((verb, options)) = args.split_first() else {
        println!("{USAGE}");
        return Ok(());
    };
    let _lease = match verb.to_str() {
        Some(
            "gate" | "test" | "compare" | "compare-parse" | "compare-fmt" | "compare-lint" | "lint-catalog" | "fuzz",
        ) => Some(machine_lease()?),
        _ => None,
    };
    match verb.to_str() {
        Some("--help" | "-h") if options.is_empty() => {
            println!("{USAGE}");
            Ok(())
        }
        Some("lint-catalog") if options.is_empty() => catalog::run(false),
        Some("lint-catalog") if options == ["--write"] => catalog::run(true),
        Some("lint-catalog") if matches!(options.len(), 3 | 5) && options[0] == "--compare" => {
            let sources = (options.len() == 5).then(|| (options[3].as_os_str(), options[4].as_os_str()));
            catalog::compare_installed(
                options[1].to_str().ok_or(USAGE)?,
                options[2].to_str().ok_or(USAGE)?,
                sources,
            )
        }
        Some("compare-lint") if options.is_empty() => {
            cargo(&["test", "--locked", "-p", "rsc-lint", "--test", "clippy"], &[])?;
            for channel in ["1.78.0", "stable", "nightly-2026-04-01", pinned_channel()?] {
                compare::lint(channel)?;
            }
            Ok(())
        }
        Some("compare-fmt") if matches!(options, [flag, _, ..] if flag == "--manifest") => cargo(
            &[
                "run",
                "--release",
                "--locked",
                "-p",
                "rsc-fmt",
                "--example",
                "compare",
                "--",
            ],
            &options[1..],
        ),
        Some("compare-lint") if options == ["--record"] => compare::record(),
        Some("compare-lint") if options == ["--pinned"] => compare::selected(&[], None),
        Some("compare-lint") if options.iter().any(|arg| arg == "--pinned") => {
            Err("use `--pinned` alone for all fixtures or supply only the rule names".into())
        }
        Some("compare-lint") if options.first().is_some_and(|arg| arg == "--feature-corpus") => {
            if options.len() != 2 && !(options.len() == 4 && options[2] == "--targets") {
                return Err(USAGE.into());
            }
            compare::feature_corpus(&options[1..])
        }
        Some("compare-lint") => compare::selected(options, None),
        Some("compare-parse") if !options.is_empty() => {
            let mut args = vec![OsString::from("--parse")];
            args.extend_from_slice(options);
            compare::run(&args)
        }
        Some("compare") if !options.is_empty() => compare::run(options),
        Some("fuzz") => fuzz::run(options),
        Some("std-stability") if options.is_empty() => stability::generate(),
        Some("unicode") => unicode::generate(options),
        Some("fix") => fix(options),
        Some("test") => cargo(&["test", "--locked", "--all-features"], options),
        Some("gate") if options.is_empty() => {
            fix(&[])?;
            check()
        }
        Some("gate") if options == ["--check"] => check(),
        _ => Err(USAGE.to_owned()),
    }
}

/// Holds the shared machine lease until the last child of the command exits.
fn machine_lease() -> Result<File, String> {
    let path = env::temp_dir().join("rsc-tests.lock");
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match file.try_lock_shared() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(30) => {
                thread::sleep(Duration::from_millis(25))
            }
            Err(e) => return Err(format!("machine lease {}: {e}", path.display())),
        }
    }
}

fn fix(options: &[OsString]) -> Result<(), String> {
    // Only a list of package pairs has the same meaning for both tools.
    if !options.is_empty()
        && options
            .chunks(2)
            .all(|pair| matches!(pair, [flag, _] if flag == "-p" || flag == "--package"))
    {
        cargo(&["fmt"], options)?;
    } else {
        format_sources(false)?;
    }
    cargo(
        &[
            "clippy",
            "--locked",
            "--all-features",
            "--all-targets",
            "--fix",
            "--allow-dirty",
            "--allow-staged",
        ],
        options,
    )
}

fn format_sources(check: bool) -> Result<(), String> {
    let options: &[OsString] = if check { &[OsString::from("--check")] } else { &[] };
    cargo(&["fmt", "--all"], options)?;
    for manifest in STANDALONE {
        cargo(&["fmt", "--manifest-path", manifest], options)?;
    }
    Ok(())
}

fn check() -> Result<(), String> {
    format_sources(true)?;
    for args in [
        ["clippy", "--workspace", "--locked", "--all-features", "--all-targets"].as_slice(),
        &["test", "--workspace", "--locked", "--all-features"],
        &[
            "doc",
            "--workspace",
            "--locked",
            "--all-features",
            "--no-deps",
            "--document-private-items",
        ],
    ] {
        cargo(args, &[])?;
    }
    // The tests replay saved inputs without building libFuzzer. Cache its locked sources before the offline checks.
    cargo(&["fetch", "--locked", "--manifest-path", "fuzz/Cargo.toml"], &[])?;
    for manifest in std::iter::once("Cargo.toml").chain(STANDALONE) {
        cargo(
            &[
                "deny",
                "--manifest-path",
                manifest,
                "--workspace",
                "--frozen",
                "check",
                "all",
            ],
            &[],
        )?;
    }
    catalog::run(false)?;
    compare::lint(pinned_channel()?)?;
    compare::run(&["crates/rsc-syntax/tests/fixtures".into(), "fuzz/corpus/lexer".into()])?;
    compare::run(&["--parse".into(), "--all-editions".into(), "fuzz/corpus/parser".into()])
}

fn cargo(args: &[&str], options: &[OsString]) -> Result<(), String> {
    let mut task = command("cargo")?;
    task.args(args).args(options);
    step(&format!("cargo {}", args.join(" ")), &mut task)
}

fn command(program: &str) -> Result<Command, String> {
    Ok(command_on(pinned_channel()?, program))
}

fn pinned_channel() -> Result<&'static str, String> {
    TOOLCHAIN
        .lines()
        .find_map(|line| line.strip_prefix("channel = \"")?.strip_suffix('"'))
        .ok_or_else(|| "rust-toolchain.toml must name the pinned channel".to_owned())
}

fn command_on(channel: &str, program: &str) -> Command {
    let mut command = Command::new("rustup");
    command
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .args(["run", channel, program])
        .env("RUSTUP_TOOLCHAIN", channel)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "")
        .env("RUSTFLAGS", "")
        .env("RUSTDOCFLAGS", "-Dwarnings");
    for (name, _) in env::vars_os() {
        let key = name.to_string_lossy().to_ascii_uppercase();
        if matches!(
            key.as_str(),
            "RUSTC"
                | "RUSTDOC"
                | "RUSTC_BOOTSTRAP"
                | "CARGO_ENCODED_RUSTFLAGS"
                | "CARGO_ENCODED_RUSTDOCFLAGS"
                | "CARGO_BUILD_TARGET"
        ) || key.starts_with("CARGO_PROFILE_")
            || key.starts_with("CARGO_TARGET_") && (key.ends_with("_RUSTFLAGS") || key.ends_with("_RUSTDOCFLAGS"))
        {
            command.env_remove(name);
        }
    }
    command
}

fn step(step: &str, command: &mut Command) -> Result<(), String> {
    eprintln!("{step}");
    let failed = |error: io::Error| format!("{step} failed. {error}");
    let mut child = command.spawn().map_err(failed)?;
    wait(step, &mut child)
}

fn wait(step: &str, child: &mut Child) -> Result<(), String> {
    let status = exit_status(step, child)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{step} failed ({status})"))
    }
}

fn exit_status(step: &str, child: &mut Child) -> Result<ExitStatus, String> {
    let failed = |error: io::Error| format!("{step} failed. {error}");
    let start = Instant::now();
    while start.elapsed() < STEP_LIMIT {
        if let Some(status) = child.try_wait().map_err(failed)? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(25));
    }
    child.kill().map_err(failed)?;
    child.wait().map_err(failed)?;
    Err(format!("{step} exceeded {} seconds", STEP_LIMIT.as_secs()))
}
