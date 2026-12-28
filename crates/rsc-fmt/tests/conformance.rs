//! The upstream suite supplies independent bytes for both default formatting profiles.

use rsc_fmt::{Options, StyleEdition, edits};
use rsc_syntax::parse;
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
            exact: 813,
            compiler: 34,
            comments: 12
        }
    );
    Ok(())
}

/// An editor formats the rows of eight cursors in each file. A later format of the complete file must still give the pinned
/// bytes: an edit that loses an import, a comment or a brace changes them.
#[test]
fn edits_of_some_rows_keep_the_layout_of_the_file() -> io::Result<()> {
    let suite = pinned::Suite::load(&Path::new(pinned::ROOT).join("cases.tsv"))?;
    let mut failed = Vec::new();
    for profile in &suite.profiles {
        let edition = comparison::edition(profile.year).expect("a pinned edition");
        let style = if profile.style == "2024" {
            StyleEdition::E2024
        } else {
            StyleEdition::E2021
        };
        let (source, target) = (&suite.files[profile.input], &suite.files[profile.target]);
        let tree = parse(source, edition);
        let mut rows: Vec<_> = (0..8)
            .map(|part| source.len() * part / 8)
            .flat_map(|at| edits(&tree, target, at..at))
            .collect();
        rows.dedup();
        let mut mixed = source.clone();
        for (old, new) in rows.into_iter().rev() {
            mixed.splice(old, target[new].iter().copied());
        }
        let tree = parse(&mixed, edition);
        if !matches!(comparison::format(&tree, Options::new(style)), Ok(text) if text == *target) {
            failed.push((profile.input, profile.year, profile.style));
        }
    }
    assert_eq!(failed, []);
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
