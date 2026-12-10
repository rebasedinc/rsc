//! The pinned compiler checks the token tree that a macro actually observes.

use std::{
    env, fs,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "support/rustc.rs"]
mod support;

/// A formatter must preserve macro arguments for guarded hashes and the pinned emoji lifetime prefix.
#[test]
fn macro_arguments_across_editions() -> Result<(), Box<dyn std::error::Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = env::temp_dir().join(format!("rsc-macro-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = witnesses(&dir);
    fs::remove_dir_all(&dir)?;
    result
}

fn witnesses(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let hashes = include_str!("fixtures/hashes.rs");
    let spaced = hashes.replace("###", "# # #");
    let lifetime = include_str!("fixtures/lifetime_prefix.rs");
    for (edition, source, diagnostic) in [
        ("2021", hashes, None),
        ("2024", hashes, Some("reserved multi-hash token is forbidden")),
        ("2024", spaced.as_str(), None),
        ("2015", lifetime, None),
        ("2018", lifetime, None),
        ("2021", lifetime, Some("prefix `'🐛` is unknown")),
        ("2024", lifetime, Some("prefix `'🐛` is unknown")),
    ] {
        let file = dir.join("witness.rs");
        fs::write(&file, source)?;
        let log = dir.join("stderr");
        let (status, stderr) = support::run(
            Command::new("rustc")
                .args([
                    "--emit=metadata",
                    "--crate-type=lib",
                    "--color=never",
                    "--edition",
                    edition,
                    "--out-dir",
                ])
                .arg(dir)
                .arg(file),
            &log,
        )?;
        if status.success() != diagnostic.is_none() || diagnostic.is_some_and(|text| !stderr.contains(text)) {
            return Err(format!("edition {edition}, {source:?}, {status}: {stderr}").into());
        }
    }
    Ok(())
}
