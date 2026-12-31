//! Compares the public syntax tree with the pinned compiler's crate-root parser.

use std::{
    ffi::OsString,
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use rsc_syntax::{Edition, Element, parse};
use rustc_errors::{DiagCtxt, DiagInner, emitter::Emitter};
use rustc_parse::{lexer::StripTokens, new_parser_from_source_str};
use rustc_session::parse::ParseSess;
use rustc_span::{
    FileName, create_session_globals_then,
    edition::Edition as RustEdition,
    fatal_error::catch_fatal_errors,
    source_map::{FilePathMapping, SourceMap},
};

struct Capture {
    map: Arc<SourceMap>,
    errors: Arc<Mutex<Vec<Range<usize>>>>,
}
impl Emitter for Capture {
    fn source_map(&self) -> Option<&SourceMap> {
        Some(&self.map)
    }
    fn emit_diagnostic(&mut self, diagnostic: DiagInner) {
        if diagnostic.is_error() {
            let range = diagnostic.span.primary_span().map_or(0..0, |s| {
                let file = self.map.lookup_source_file(s.lo());
                file.original_relative_byte_pos(s.lo()).0 as usize..file.original_relative_byte_pos(s.hi()).0 as usize
            });
            self.errors.lock().expect("compiler diagnostic lock").push(range);
        }
    }
}

fn compiler(bytes: &[u8], edition: Edition) -> Result<Option<Range<usize>>, String> {
    let src = match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => {
            return Ok(Some(
                e.valid_up_to()..e.valid_up_to() + e.error_len().unwrap_or(bytes.len() - e.valid_up_to()),
            ));
        }
    };
    let edition = match edition {
        Edition::E2015 => RustEdition::Edition2015,
        Edition::E2018 => RustEdition::Edition2018,
        Edition::E2021 => RustEdition::Edition2021,
        Edition::E2024 => RustEdition::Edition2024,
    };
    create_session_globals_then(edition, &[], None, || {
        let map = Arc::new(SourceMap::new(FilePathMapping::empty()));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let dcx = DiagCtxt::new(Box::new(Capture {
            map: map.clone(),
            errors: errors.clone(),
        }));
        let sess = ParseSess::with_dcx(dcx, map);
        let result = catch_fatal_errors(std::panic::AssertUnwindSafe(|| {
            match new_parser_from_source_str(
                &sess,
                FileName::Custom("input.rs".into()),
                src.into(),
                StripTokens::ShebangAndFrontmatter,
            ) {
                Ok(mut parser) => {
                    if let Err(e) = parser.parse_crate_mod() {
                        e.emit();
                    }
                }
                Err(diagnostics) => {
                    for d in diagnostics {
                        d.emit();
                    }
                }
            }
            sess.dcx().emit_stashed_diagnostics();
        }));
        let first = errors.lock().map_err(|e| e.to_string())?.first().cloned();
        if result.is_err() && first.is_none() {
            return Err("compiler fatal error without a diagnostic".into());
        }
        Ok(first)
    })
}

pub(super) fn run(args: &[OsString]) -> Result<(), String> {
    let (check_spans, args) = match args {
        [flag, rest @ ..] if flag == "--check-spans" => (true, rest),
        _ => (false, args),
    };
    let Some((mode, roots)) = args.split_first() else {
        return Err("Supply an edition and input paths".into());
    };
    let mut cases = Vec::new();
    if mode == "--manifest" && roots.len() == 1 {
        let entries = fs::read_to_string(&roots[0]).map_err(|e| e.to_string())?;
        for line in entries.lines() {
            let (edition, path) = line.split_once('\t').ok_or("expected EDITION, tab, and a path")?;
            cases.push((read_edition(edition)?, PathBuf::from(path)));
        }
    } else {
        let selected;
        let editions = if mode == "--all-editions" {
            &super::EDITIONS[..]
        } else {
            selected = [read_edition(mode.to_str().ok_or("invalid edition")?)?];
            &selected
        };
        for root in roots {
            for path in super::input_files(Path::new(root))? {
                cases.extend(editions.iter().map(|&edition| (edition, path.clone())));
            }
        }
    }
    if cases.is_empty() {
        return Err("Empty parser qualification set".into());
    }
    let mut accepted = 0;
    let mut rejected = 0;
    let mut same_span = 0;
    let mut mismatches = 0;
    for (edition, path) in &cases {
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let expected = compiler(&bytes, *edition)?;
        let tree = parse(&bytes, *edition);
        let actual = tree.blocking_error();
        let mut stack = vec![tree.root().children()];
        let mut offset = 0;
        while let Some(children) = stack.last_mut() {
            match children.next() {
                Some(Element::Node(node)) => stack.push(node.children()),
                Some(Element::Token(_, range)) if range.start == offset && range.end > offset => offset = range.end,
                Some(Element::Token(_, range)) => {
                    return Err(format!(
                        "{}: tree gap or overlap after {offset}: {range:?}",
                        path.display()
                    ));
                }
                None => {
                    stack.pop();
                }
            }
        }
        if offset != bytes.len() {
            return Err(format!(
                "{}: tree covers {offset} of {} bytes",
                path.display(),
                bytes.len()
            ));
        }
        if expected.is_some() {
            rejected += 1;
        } else {
            accepted += 1;
        }
        if expected.is_some() != actual.is_some() {
            mismatches += 1;
            println!("DIFF\t{edition:?}\t{}\t{expected:?}\t{actual:?}", path.display());
        } else if let (Some(range), Some(error)) = (expected, actual) {
            if range == error.range {
                same_span += 1;
            } else if check_spans {
                println!("SPAN\t{edition:?}\t{}\t{range:?}\t{error:?}", path.display());
            }
        }
    }
    println!(
        "{} file/edition comparisons; compiler accepted {accepted}, rejected {rejected}; {same_span} matching first error spans; {mismatches} acceptance mismatches",
        cases.len()
    );
    if mismatches != 0 || (check_spans && same_span != rejected) {
        Err("parser qualification failed".into())
    } else {
        Ok(())
    }
}

fn read_edition(name: &str) -> Result<Edition, String> {
    match name {
        "2015" => Ok(Edition::E2015),
        "2018" => Ok(Edition::E2018),
        "2021" => Ok(Edition::E2021),
        "2024" => Ok(Edition::E2024),
        _ => Err(format!("unknown edition {name}")),
    }
}
