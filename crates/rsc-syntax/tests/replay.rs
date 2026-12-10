//! Replays every committed fuzz input during the ordinary syntax tests.

use std::{fs, io, path::Path};

#[path = "../../../fuzz/check.rs"]
mod check;
#[path = "../../../fuzz/parser_check.rs"]
mod parser_check;

/// A saved input must retain every byte and the encoding status of each token on every supported host.
#[test]
fn committed_lexer_corpus() -> io::Result<()> {
    replay("lexer", check::input)
}

/// Saved parser failures must retain one leaf owner per source byte after syntax recovery.
#[test]
fn committed_parser_corpus() -> io::Result<()> {
    replay("parser", parser_check::input)
}

fn replay(target: &str, check: fn(&[u8])) -> io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fuzz/corpus")
        .join(target);
    let mut files = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
    files.sort_by_key(fs::DirEntry::file_name);
    assert!(!files.is_empty(), "the {target} corpus is empty");
    for entry in files {
        assert!(
            entry.file_type()?.is_file(),
            "unexpected corpus entry {:?}",
            entry.path()
        );
        check(&fs::read(entry.path())?);
    }
    Ok(())
}
