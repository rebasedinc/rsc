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

#[path = "../fuzz/check_reparse.rs"]
mod check_reparse;

/// Saved edits can split a string or move a following item. Undo must recover every original token and edge.
#[test]
fn committed_reparse_corpus() -> io::Result<()> {
    replay("reparse", check_reparse::input)
}

/// Recovery can change the next edit's grammar entry. Compare each intermediate revision, including undo.
/// The fixed seed exercises insertions, deletions and replacements at physical offsets in each parser input.
#[test]
fn edits_of_parser_inputs_preserve_clean_trees() -> io::Result<()> {
    use rsc_syntax::{Edition, ParseRevision, parse};
    replay("parser", |bytes| {
        let mut seed = 0x31d5_36a7_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed as usize
        };
        let inserts: &[&[u8]] = &[
            b"",
            b" ",
            b"\xff",
            b"0",
            b"/*",
            b"*/",
            b"}",
            b"fn f() {}",
            b"\n",
            "λ".as_bytes(),
        ];
        let mut sources = vec![bytes.to_vec()];
        for i in 0..24 {
            let mut source = sources.last().unwrap().clone();
            let at = next() % (source.len() + 1);
            let end = at + (next() % 4).min(source.len() - at);
            source.splice(at..end, inserts[next() % inserts.len()].iter().copied());
            sources.push(source);
            if i % 3 == 2 {
                sources.push(bytes.to_vec());
            }
        }
        for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
            let mut revision = ParseRevision::new(bytes, edition);
            for source in &sources[1..] {
                revision = revision.update(source);
                assert_eq!(revision.tree(), &parse(source, edition));
            }
        }
    })
}
