//! Compares rsc with the actual compiler component from this repository's toolchain.

#![feature(rustc_private)]

extern crate rustc_driver as _;
extern crate rustc_errors;
extern crate rustc_lexer;
extern crate rustc_literal_escaper;
extern crate rustc_parse;
extern crate rustc_parse_format;
extern crate rustc_session;
extern crate rustc_span;

mod literal;
mod parse;
mod placeholders;
mod project;
mod source;

use std::{env, fs, path::PathBuf, process::ExitCode};

use rsc_syntax::{Edition, Error, Kind, Token, lex};
use source::Source;

const EDITIONS: [Edition; 4] = [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    if env::args_os().nth(1).is_some_and(|arg| arg == "--parse") {
        let args = env::args_os().skip(2).collect::<Vec<_>>();
        return std::thread::Builder::new()
            .name("pinned parser".into())
            .stack_size(32 * 1024 * 1024)
            .spawn(move || parse::run(&args))
            .map_err(|e| e.to_string())?
            .join()
            .map_err(|_| "the parser comparison panicked".to_owned())?;
    }
    let roots: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    if roots.is_empty() {
        return Err("Supply at least one corpus directory or input file".into());
    }
    verify_identifiers()?;
    let mut failures = 0;
    for root in roots {
        let files = input_files(&root)?;
        let mut tokens = 0u64;
        let mut bytes = 0u64;
        let mut malformed = 0;
        let mut failed = 0;
        for path in &files {
            let input = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            if input.len() >= u32::MAX as usize {
                return Err(format!("{} exceeds the compiler source limit", path.display()));
            }
            let source = Source::new(&input);
            malformed += usize::from(std::str::from_utf8(&input).is_err());
            bytes += input.len() as u64;
            for edition in EDITIONS {
                match compare(&input, &source, edition) {
                    Ok(count) => tokens += count,
                    Err(e) => {
                        failed += 1;
                        if failed <= 24 {
                            eprintln!("{} {edition:?} {e}", path.display());
                        }
                    }
                }
            }
        }
        println!(
            "{}: {} files, {bytes} bytes, {malformed} malformed UTF-8 files, {tokens} tokens across four editions, {failed} failed file/edition comparisons",
            root.file_name().unwrap_or(root.as_os_str()).to_string_lossy(),
            files.len()
        );
        failures += failed;
    }
    if failures == 0 {
        Ok(())
    } else {
        Err(format!("{failures} failed file/edition comparisons"))
    }
}

fn input_files(root: &std::path::Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        let metadata = fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if metadata.is_dir() {
            for entry in fs::read_dir(&path).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                if entry.file_name() != ".git" && entry.file_name() != "target" {
                    pending.push(entry.path());
                }
            }
        } else if metadata.is_file() && (path == root || path.extension().is_some_and(|e| e == "rs")) {
            files.push(path);
        }
    }
    if files.is_empty() {
        return Err(format!("No Rust inputs in {}", root.display()));
    }
    files.sort_unstable();
    Ok(files)
}

fn compare(bytes: &[u8], source: &Source<'_>, edition: Edition) -> Result<u64, String> {
    let mut actual = lex(bytes, edition);
    let mut count = 0;
    if source.bom != 0 {
        let expected = Token {
            range: 0..source.bom,
            kind: Kind::Bom,
            error: None,
        };
        if actual.next() != Some(expected) {
            return Err("missing byte-order mark".into());
        }
        count += 1;
    }
    let mut pos = 0;
    if let Some(len) = rustc_lexer::strip_shebang(&source.text) {
        let range = source.bom..source.physical(len);
        let error = std::str::from_utf8(&bytes[range.clone()])
            .is_err()
            .then_some(Error::InvalidUtf8);
        if actual.next()
            != Some(Token {
                range,
                kind: Kind::Shebang,
                error,
            })
        {
            return Err("shebang disagrees".into());
        }
        pos = len;
        count += 1;
    }
    let mut preamble = true;
    while let Some(rest) = source.text.get(pos..).filter(|s| !s.is_empty()) {
        let indented = pos > 0 && source.text.as_bytes()[pos - 1] != b'\n';
        let expected = project::next(rest, edition, preamble, indented);
        if expected.len == 0 {
            return Err("the compiler projection did not advance".into());
        }
        let start = source.physical(pos);
        pos += expected.len;
        let range = start..source.physical(pos);
        let token = actual.next().ok_or_else(|| format!("missing token at {start}"))?;
        let class = match token.kind {
            Kind::Keyword | Kind::Punct(b'_') => Kind::Ident,
            kind => kind,
        };
        let invalid = std::str::from_utf8(&bytes[range.clone()]).is_err();
        let expected_error = if invalid {
            Some(Error::InvalidUtf8)
        } else {
            expected.error
        };
        if token.range != range
            || class != expected.kind
            || (token.error == Some(Error::InvalidUtf8)) != invalid
            || token.error != expected_error
        {
            let sample: String = rest.chars().take(36).collect();
            return Err(format!(
                "at {start} expected {:?} {range:?} {expected_error:?}, got {token:?}, source {sample:?}",
                expected.kind
            ));
        }
        if let (Kind::Literal(form), None) = (token.kind, token.error) {
            placeholders::compare(form, &rest[..expected.len]).map_err(|e| format!("at {start} {e}"))?;
        }
        preamble &= expected.kind == Kind::Whitespace;
        count += 1;
    }
    if let Some(token) = actual.next() {
        return Err(format!("extra token {token:?}"));
    }
    Ok(count)
}

/// Checks both identifier positions against every scalar the pinned compiler accepts.
fn verify_identifiers() -> Result<(), String> {
    let mut buffer = [0u8; 5];
    buffer[0] = b'a';
    for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
        let width = c.encode_utf8(&mut buffer[1..]).len();
        let start = &buffer[1..=width];
        let first = lex(start, Edition::E2015).next().expect("a scalar is nonempty");
        let accepted = |token: &Token| {
            token.error.is_none() && matches!(token.kind, Kind::Ident | Kind::Keyword | Kind::Punct(b'_'))
        };
        let begins = accepted(&first);
        let spelling = std::str::from_utf8(start).expect("encode_utf8 wrote one scalar");
        let raw = rustc_lexer::Cursor::new(spelling, rustc_lexer::FrontmatterAllowed::No).advance_token();
        if (first.error == Some(Error::InvalidIdentifier)) != (raw.kind == rustc_lexer::TokenKind::InvalidIdent) {
            return Err(format!("U+{:04X}: emoji identifier recovery differs", u32::from(c)));
        }
        let tail = &buffer[..=width];
        let name = lex(tail, Edition::E2015).next().expect("a name is nonempty");
        let continues = accepted(&name) && name.range.end == tail.len();
        if (begins, continues) != (rustc_lexer::is_id_start(c), rustc_lexer::is_id_continue(c)) {
            return Err(format!(
                "U+{:04X}: rsc identifier start={begins}, continue={continues}; compiler start={}, continue={}",
                u32::from(c),
                rustc_lexer::is_id_start(c),
                rustc_lexer::is_id_continue(c)
            ));
        }
    }
    println!("All Unicode scalar values agree in both identifier positions and emoji recovery");
    Ok(())
}
