//! Replay the three committed lint corpora with the production interfaces.

use std::{fs, io, path::Path};

#[path = "../fuzz/check_config.rs"]
mod check_config;
#[path = "../fuzz/check_rules.rs"]
mod check_rules;
#[path = "../fuzz/check_source.rs"]
mod check_source;

/// A saved reader defect can lose its physical definition range.
/// A saved evaluator defect can report text outside the source or reorder findings.
#[test]
fn saved_lint_inputs_preserve_physical_ranges() -> io::Result<()> {
    for (target, run) in [
        ("lint_rules", check_rules::input as fn(&[u8])),
        ("lint_config", check_config::input),
        ("lint", check_source::input),
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fuzz/corpus")
            .join(target);
        let mut entries = fs::read_dir(path)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        assert!(!entries.is_empty(), "empty {target} corpus");
        for entry in entries {
            assert!(entry.file_type()?.is_file(), "unexpected corpus member");
            run(&fs::read(entry.path())?);
        }
    }
    Ok(())
}
