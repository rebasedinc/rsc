//! The upstream suite supplies independent bytes for both default formatting profiles.

use std::{
    env, fs, io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "support/comparison.rs"]
mod comparison;
#[path = "support/pinned.rs"]
mod pinned;

/// A style or grammar change must match the pinned bytes and leave its answer stable on a second pass.
#[test]
fn pinned_default_styles() -> io::Result<()> {
    let suite = pinned::Suite::load(&Path::new(pinned::ROOT).join("cases.tsv"))?;
    assert_eq!(
        suite.check()?,
        pinned::Totals {
            exact: 816,
            compiler: 37,
            comments: 6
        }
    );
    Ok(())
}

/// The approved target for issue 5730 uses the source. Checking only that target hides a changed reference.
#[test]
fn replay_rejects_a_changed_original_behind_a_correction() -> Result<(), Box<dyn std::error::Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = env::temp_dir().join(format!("rsc-fmt-replay-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = changed_original(&dir);
    fs::remove_dir_all(&dir)?;
    let error = result.err().expect("replay accepted a changed original reference");
    assert_eq!(
        error.to_string(),
        "source/issue_5730.rs (2015, 2021): expected/issue_5730.rs differs at byte 0"
    );
    Ok(())
}

fn changed_original(dir: &Path) -> io::Result<pinned::Suite> {
    let suite = pinned::Suite::load(&Path::new(pinned::ROOT).join("cases.tsv"))?;
    suite.save(dir)?;
    let reference = dir.join("expected/issue_5730.rs");
    let mut bytes = fs::read(&reference)?;
    bytes[0] = b'M';
    fs::write(reference, bytes)?;
    pinned::Suite::load(&dir.join("cases.tsv"))
}
