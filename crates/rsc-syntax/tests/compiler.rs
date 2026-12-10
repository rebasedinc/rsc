//! The pinned compiler checks the token tree that a macro actually observes.

use std::{
    env, fs, io,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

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
        let mut child = Command::new("rustc")
            .args([
                "--emit=metadata",
                "--crate-type=lib",
                "--color=never",
                "--edition",
                edition,
                "--out-dir",
            ])
            .arg(dir)
            .arg(file)
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log)?)
            .spawn()?;
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() >= Duration::from_secs(30) {
                child.kill()?;
                child.wait()?;
                return Err(io::Error::new(io::ErrorKind::TimedOut, "macro witness exceeded 30 seconds").into());
            }
            thread::sleep(Duration::from_millis(10));
        };
        let stderr = fs::read_to_string(log)?;
        if status.success() != diagnostic.is_none() || diagnostic.is_some_and(|text| !stderr.contains(text)) {
            return Err(format!("edition {edition}, {source:?}, {status}: {stderr}").into());
        }
    }
    Ok(())
}
