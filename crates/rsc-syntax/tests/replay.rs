//! Replays every committed fuzz input during the ordinary syntax tests.

use std::{fs, io, path::Path};

#[path = "../../../fuzz/check.rs"]
mod check;

/// A saved input must retain every byte and the encoding status of each token on every supported host.
#[test]
fn committed_lexer_corpus() -> io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus/lexer");
    let mut files = fs::read_dir(&dir)?.collect::<io::Result<Vec<_>>>()?;
    files.sort_by_key(fs::DirEntry::file_name);
    assert!(!files.is_empty(), "the lexer corpus is empty");
    for entry in files {
        assert!(
            entry.file_type()?.is_file(),
            "unexpected corpus entry {:?}",
            entry.path()
        );
        check::input(&fs::read(entry.path())?);
    }
    Ok(())
}
