//! Capture the pinned suite once. Replay reads the saved files without starting rustfmt.

use super::{Result, pinned, reference, run_tool, with_workspace};
use pinned::{Suite, Totals, identical, read};
use std::{
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

const TOOLCHAIN: &[u8] = include_bytes!("../../../../rust-toolchain.toml");

pub(super) fn capture(manifest: &Path, destination: &Path) -> Result<()> {
    let mut suite = Suite::load(manifest)?;
    capture_into(destination, |work| {
        verify_reference(work, &mut suite)?;
        suite.save(destination)?;
        replay(&destination.join("cases.tsv"))
    })
}

fn capture_into<T>(destination: &Path, save: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    fs::create_dir(destination).map_err(|e| format!("cannot create {}: {e}", destination.display()))?;
    let result = with_workspace(|work| {
        fs::write(work.join("rustfmt.toml"), [])?;
        fs::write(destination.join("rust-toolchain.toml"), TOOLCHAIN)?;
        fs::write(destination.join("rustfmt.toml"), [])?;
        for (tool, flag) in [("rustc", "-Vv"), ("cargo", "-Vv"), ("rustfmt", "--version")] {
            let output = fs::File::create(destination.join(format!("{tool}.txt")))?;
            let status = run_tool(Command::new(tool).arg(flag).stdout(output))?;
            if !status.success() {
                return Err(format!("{tool} {flag} failed ({status})").into());
            }
        }
        identity(destination)?;
        save(work)
    });
    if result.is_err() {
        fs::remove_dir_all(destination)?;
    }
    result
}

fn identity(root: &Path) -> Result<()> {
    identical(
        "rust-toolchain.toml",
        &read(&root.join("rust-toolchain.toml"))?,
        TOOLCHAIN,
    )?;
    identical("rustfmt.toml", &read(&root.join("rustfmt.toml"))?, b"")?;
    let mut host = None;
    for (tool, revision) in [
        ("rustc", "61893d56367670287cae0462cb6618d050a27b2f"),
        ("cargo", "39eba940bf913a566c4763c836cbe24b9f975200"),
    ] {
        let info = String::from_utf8(read(&root.join(format!("{tool}.txt")))?)?;
        let field = |prefix| info.lines().find_map(|line| line.strip_prefix(prefix));
        let machine = field("host: ").filter(|s| !s.is_empty()).ok_or("missing tool host")?;
        if field("commit-hash: ") != Some(revision) || host.as_deref().is_some_and(|h| h != machine) {
            return Err(format!("unexpected {tool} revision or host").into());
        }
        host = Some(machine.to_owned());
    }
    let version = String::from_utf8(read(&root.join("rustfmt.txt"))?)?;
    if version.trim_end() != "rustfmt 1.12.0-nightly (61893d5636 2026-12-04)" {
        return Err("unexpected rustfmt version".into());
    }
    Ok(())
}

fn verify_reference(work: &Path, suite: &mut Suite) -> Result<()> {
    let start = Instant::now();
    suite.profiles.sort_by_key(|p| (p.year, p.style));
    for group in suite.profiles.chunk_by(|a, b| (a.year, a.style) == (b.year, b.style)) {
        for batch in group.chunks(32) {
            let mut names = Vec::new();
            for profile in batch {
                let name = work.join(format!("case{}.rs", names.len()));
                fs::write(&name, &suite.files[profile.input])?;
                names.push(name);
            }
            for pass in 1..=2 {
                if start.elapsed() > Duration::from_secs(570) {
                    return Err("the fixture comparison exceeded 570 seconds".into());
                }
                reference(work, batch[0].year, batch[0].style, &names)?;
                for (profile, name) in batch.iter().zip(&names) {
                    let label = format!(
                        "{} ({}, {}) rustfmt pass {pass}",
                        profile.input, profile.year, profile.style
                    );
                    identical(&label, &read(name)?, &suite.files[&profile.reference])?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn replay(manifest: &Path) -> Result<()> {
    identity(manifest.parent().ok_or("missing snapshot directory")?)?;
    let suite = Suite::load(manifest)?;
    let Totals {
        exact,
        compiler,
        comments,
    } = suite.check()?;
    println!(
        "{} profiles: {exact} exact, {compiler} compiler corrections, {comments} comment corrections",
        suite.profiles.len()
    );
    Ok(())
}
