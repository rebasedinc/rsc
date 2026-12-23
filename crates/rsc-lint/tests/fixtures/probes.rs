//! Small library crates with the recorded answers of the pinned Clippy driver and of the native rules.
//!
//! `probes/NAME.rs` selects its rules with `#![warn(..)]`. `probes/NAME.EDITION.txt` lists the findings of both sides.
//! A line starts with a space when both sides give it, with `-` when only the driver gives it, and with `+` when only
//! the native rules give it. A finding has its range, its rule and its message. The indented lines below are its edits.
//! A directory below `probes` holds the probes of its own `clippy.toml`.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    ops::Range,
    path::{Path, PathBuf},
};

/// The start line, start column, end line and end column of a range, from 1.
type Place = [usize; 4];

/// The edits of each finding by its place, its rule and its message.
pub(crate) type Findings = BTreeMap<(Place, String), Vec<String>>;

/// One crate of one file in one edition.
pub(crate) struct Probe {
    pub(crate) path: PathBuf,
    pub(crate) source: String,
    pub(crate) edition: String,
    record: PathBuf,
    saved: String,
}

/// The side of a record that a caller checks.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Driver,
    Native,
}

/// Read each record below `root` with its source. A source without a record is an error, because no test would run it.
pub(crate) fn read(root: &Path) -> Result<Vec<Probe>, String> {
    let text = |path: &Path| fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
    let list = |directory: &Path| -> Result<Vec<PathBuf>, String> {
        let entries = fs::read_dir(directory).map_err(|e| format!("{}: {e}", directory.display()))?;
        let mut paths = entries
            .map(|entry| entry.map(|e| e.path()).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        paths.sort();
        Ok(paths)
    };
    let mut paths = list(root)?;
    for directory in paths.clone().iter().filter(|p| p.is_dir()) {
        paths.extend(list(directory)?);
    }
    let mut unused: BTreeSet<_> = paths.iter().filter(|p| p.extension() == Some("rs".as_ref())).collect();
    let mut probes = Vec::new();
    for record in paths.iter().filter(|p| p.extension() == Some("txt".as_ref())) {
        let name = record.with_extension("");
        let path = name.with_extension("rs");
        unused.remove(&path);
        probes.push(Probe {
            source: text(&path)?,
            edition: name.extension().unwrap_or_default().to_string_lossy().into_owned(),
            saved: text(record)?,
            record: record.clone(),
            path,
        });
    }
    match unused.first() {
        Some(path) => Err(format!("{} has no record", path.display())),
        None => Ok(probes),
    }
}

impl Probe {
    fn place(&self, range: Range<usize>) -> Place {
        let at = |offset: usize| {
            let before = self.source.as_bytes().get(..offset).unwrap_or_default();
            let line = before.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            [before.iter().filter(|&&b| b == b'\n').count() + 1, offset - line + 1]
        };
        let ([a, b], [c, d]) = (at(range.start), at(range.end));
        [a, b, c, d]
    }

    /// The key of a finding. `message` is a string literal: the JSON text of the driver or the `Debug` form of Rust.
    pub(crate) fn finding(&self, range: Range<usize>, rule: &str, message: &str) -> (Place, String) {
        (self.place(range), format!("{rule} {message}"))
    }

    /// One edit of a finding. `text` is a string literal.
    pub(crate) fn edit(&self, range: Range<usize>, mode: &str, text: &str) -> String {
        format!("{} {mode} {text}", shown(self.place(range)))
    }

    /// The findings that the record holds for one side.
    pub(crate) fn saved(&self, side: Side) -> Result<Findings, String> {
        let other = if side == Side::Driver { '+' } else { '-' };
        let mut found = Findings::new();
        for line in self.saved.lines().filter(|line| !line.starts_with(other)) {
            let read = || {
                let line = line.get(1..)?;
                if let Some(edit) = line.strip_prefix("    ") {
                    return Some((None, edit));
                }
                let (place, text) = line.split_once(' ')?;
                let mut numbers = place.split([':', '.']).filter(|n| !n.is_empty()).map(str::parse);
                let mut next = || numbers.next()?.ok();
                Some((Some([next()?, next()?, next()?, next()?]), text))
            };
            match read() {
                Some((Some(place), text)) => drop(found.insert((place, text.to_owned()), Vec::new())),
                Some((None, edit)) => found
                    .last_entry()
                    .ok_or_else(|| format!("{}: an edit without a finding", self.record.display()))?
                    .get_mut()
                    .push(edit.to_owned()),
                None => return Err(format!("{}: unreadable line {line:?}", self.record.display())),
            }
        }
        Ok(found)
    }

    /// Compare one side with the record, or `write` this side to the record.
    pub(crate) fn check(&self, side: Side, found: &Findings, write: bool) -> Result<(), String> {
        let saved = self.saved(side)?;
        if saved == *found {
            return Ok(());
        }
        if !write {
            let changes: String = merge(&saved, found)
                .lines()
                .filter(|line| !line.starts_with(' '))
                .fold(String::new(), |all, line| all + line + "\n");
            return Err(format!(
                "{}: `-` lines are missing and `+` lines are new\n{changes}",
                self.record.display()
            ));
        }
        let text = match side {
            Side::Driver => merge(found, &self.saved(Side::Native)?),
            Side::Native => merge(&self.saved(Side::Driver)?, found),
        };
        fs::write(&self.record, text).map_err(|e| format!("{}: {e}", self.record.display()))
    }
}

fn shown([a, b, c, d]: Place) -> String {
    format!("{a}:{b}..{c}:{d}")
}

// The two sides as one list of differences.
fn merge(driver: &Findings, native: &Findings) -> String {
    let mut out = String::new();
    let mut line = |mark: char, indent: &str, text: &str| {
        out.push(mark);
        out.push_str(indent);
        out.push_str(text);
        out.push('\n');
    };
    for key in driver.keys().chain(native.keys()).collect::<BTreeSet<_>>() {
        let (a, b) = (driver.get(key), native.get(key));
        let mark = match (a, b) {
            (Some(_), Some(_)) => ' ',
            (Some(_), None) => '-',
            _ => '+',
        };
        line(mark, "", &format!("{} {}", shown(key.0), key.1));
        let sides = if a == b {
            [(' ', a), (' ', None)]
        } else {
            [('-', a), ('+', b)]
        };
        for (mark, edits) in sides {
            for edit in edits.into_iter().flatten() {
                line(mark, "    ", edit);
            }
        }
    }
    out
}
