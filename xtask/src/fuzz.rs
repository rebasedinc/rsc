//! Builds and runs each isolated fuzz target with libFuzzer and AddressSanitizer.

use std::{ffi::OsString, fs, path::Path};

use crate::{command, step};

const FLAGS: &str = "-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=4 \
-Cllvm-args=-sanitizer-coverage-inline-8bit-counters -Cllvm-args=-sanitizer-coverage-pc-table \
-Cllvm-args=-sanitizer-coverage-trace-compares -Cllvm-args=-simplifycfg-branch-fold-threshold=0 \
--cfg fuzzing -Zsanitizer=address";

pub(super) fn run(options: &[OsString]) -> Result<(), String> {
    let usage = "Usage: cargo xtask fuzz [lexer|parser|reparse|formatter|lint_rules|lint_config|lint_catalog|lint] --build | --runs COUNT --seed SEED";
    let (target, options) = match options.split_first() {
        Some((t, rest)) if t == "parser" => ("parser", rest),
        Some((t, rest)) if t == "reparse" => ("reparse", rest),
        Some((t, rest)) if t == "formatter" => ("formatter", rest),
        Some((t, rest)) if t == "lint_rules" => ("lint_rules", rest),
        Some((t, rest)) if t == "lint_config" => ("lint_config", rest),
        Some((t, rest)) if t == "lint_catalog" => ("lint_catalog", rest),
        Some((t, rest)) if t == "lint" => ("lint", rest),
        Some((t, rest)) if t == "lexer" => ("lexer", rest),
        _ => ("lexer", options),
    };
    let mut runner = command("cargo")?;
    let budget = match options {
        [build] if build == "--build" => None,
        [runs, count, seed, value] if runs == "--runs" && seed == "--seed" => {
            let number = |v: &OsString| {
                v.to_str()
                    .and_then(|n| n.parse::<u32>().ok())
                    .filter(|&n| n != 0)
                    .ok_or(usage)
            };
            Some((number(count)?, number(value)?))
        }
        _ => return Err(usage.into()),
    };
    runner
        .env("RUSTFLAGS", FLAGS)
        .arg(if budget.is_some() { "run" } else { "build" })
        .args([
            "--locked",
            "--release",
            "--manifest-path",
            "fuzz/Cargo.toml",
            "--bin",
            target,
            "--target",
            "host-tuple",
            "--target-dir",
            "target/fuzz",
        ]);
    let Some((count, seed)) = budget else {
        return step(&format!("build the {target} fuzz target"), &mut runner);
    };
    let artifacts = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fuzz/artifacts")
        .join(target);
    fs::create_dir_all(&artifacts).map_err(|e| e.to_string())?;
    // A fresh checkout has no `target/fuzz` before the first fuzz build. The scratch directory must still be new.
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/fuzz");
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let scratch = base.join(format!("corpus-{}", std::process::id()));
    fs::create_dir(&scratch).map_err(|e| e.to_string())?;
    runner
        .args([
            "--",
            "-reload=0",
            "-timeout=10",
            "-max_total_time=480",
            "-max_len=262144",
            "-rss_limit_mb=1024",
        ])
        .arg(format!("-artifact_prefix=fuzz/artifacts/{target}/"))
        .arg(format!("-runs={count}"))
        .arg(format!("-seed={seed}"))
        .arg(&scratch)
        .arg(format!("fuzz/corpus/{target}"));
    let result = step(&format!("fuzz the {target}"), &mut runner);
    fs::remove_dir_all(scratch).map_err(|e| e.to_string())?;
    result
}
