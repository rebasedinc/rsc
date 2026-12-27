//! Resolve the original reference and the approved target for each pinned profile.

use crate::comparison;
use rsc_fmt::{Options, StyleEdition};
use rsc_syntax::parse;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Write},
    path::Path,
};

pub(crate) const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rustfmt");
const MANIFEST: &str = include_str!("../fixtures/rustfmt/cases.tsv");

pub(crate) struct Profile {
    pub(crate) year: &'static str,
    pub(crate) style: &'static str,
    pub(crate) input: &'static str,
    pub(crate) target: &'static str,
    pub(crate) reference: String,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Totals {
    pub(crate) exact: usize,
    pub(crate) compiler: usize,
    pub(crate) comments: usize,
}

pub(crate) struct Suite {
    pub(crate) profiles: Vec<Profile>,
    pub(crate) files: BTreeMap<String, Vec<u8>>,
}

/// The largest pinned file is the manifest. Limit each read to 128 KiB and one overflow byte.
pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    read_limited(path, 128)
}

pub(crate) fn read_limited(path: &Path, kib: u16) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = fs::File::open(path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other(format!("expected a file at {}", path.display())));
    }
    let limit = usize::from(kib) * 1024;
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::other(format!("{} exceeds {kib} KiB", path.display())));
    }
    Ok(bytes)
}

pub(crate) fn identical(name: &str, actual: &[u8], expected: &[u8]) -> io::Result<()> {
    if let Some(offset) = comparison::difference(actual, expected) {
        return Err(io::Error::other(format!("{name} differs at byte {offset}")));
    }
    Ok(())
}

impl Suite {
    /// Only the checked-in manifest supplies paths. A copy must retain every row and every original byte.
    pub(crate) fn load(manifest: &Path) -> io::Result<Self> {
        let root = manifest
            .parent()
            .ok_or_else(|| io::Error::other("missing suite directory"))?;
        let pin = Path::new(ROOT);
        let rows = read(manifest)?;
        identical("cases.tsv", &rows, MANIFEST.as_bytes())?;
        let mut profiles = Vec::new();
        let mut seen = BTreeSet::new();
        let mut files = BTreeMap::new();
        let mut load = |name: &str| -> io::Result<()> {
            if !files.contains_key(name) {
                let bytes = read(&root.join(name))?;
                if root != pin {
                    identical(name, &bytes, &read(&pin.join(name))?)?;
                }
                files.insert(name.to_owned(), bytes);
            }
            Ok(())
        };
        for name in ["LICENSE-APACHE", "LICENSE-MIT", "README.md"] {
            load(name)?;
        }
        for row in MANIFEST.lines() {
            let fields: Vec<_> = row.split('\t').collect();
            let [year, style, input, target] = *fields.as_slice() else {
                return Err(io::Error::other(format!("invalid pinned profile {row}")));
            };
            if comparison::edition(year).is_none() || !matches!(style, "2021" | "2024") {
                return Err(io::Error::other(format!("unknown edition in {row}")));
            }
            if !seen.insert((year, style, input)) {
                return Err(io::Error::other(format!("duplicate pinned profile {row}")));
            }
            let relative = input
                .strip_prefix("source/")
                .ok_or_else(|| io::Error::other("missing source path"))?;
            if ![input, target].iter().all(|name| {
                Path::new(name)
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
            }) {
                return Err(io::Error::other(format!("invalid pinned path in {row}")));
            }
            let mut reference = format!("style-{style}/{relative}");
            if !pin.join(&reference).try_exists()? {
                reference = format!("expected/{relative}");
            }
            if target != input && target != reference && !target.starts_with("preserved/") {
                return Err(io::Error::other(format!(
                    "unexpected target for {input} ({year}, {style})"
                )));
            }
            for name in [input, &reference, target] {
                load(name).map_err(|e| io::Error::new(e.kind(), format!("{input} ({year}, {style}): {e}")))?;
            }
            profiles.push(Profile {
                year,
                style,
                input,
                target,
                reference,
            });
        }
        files.insert("cases.tsv".into(), rows);
        Ok(Self { profiles, files })
    }

    /// A capture must never replace a reference file from an earlier comparison.
    pub(crate) fn save(&self, directory: &Path) -> io::Result<()> {
        for (name, bytes) in &self.files {
            let path = directory.join(name);
            fs::create_dir_all(
                path.parent()
                    .ok_or_else(|| io::Error::other("missing capture directory"))?,
            )?;
            fs::File::create_new(path)?.write_all(bytes)?;
        }
        Ok(())
    }

    /// Report matches, compiler corrections and comment corrections separately.
    pub(crate) fn check(&self) -> io::Result<Totals> {
        let mut counts = Totals::default();
        let mut failures = 0;
        for profile in &self.profiles {
            let Profile {
                year,
                style,
                input,
                target,
                ref reference,
            } = *profile;
            let edition = comparison::edition(year).ok_or_else(|| io::Error::other("unknown language edition"))?;
            let style_edition = match style {
                "2021" => StyleEdition::E2021,
                "2024" => StyleEdition::E2024,
                _ => return Err(io::Error::other("unknown style edition")),
            };
            let expected = &self.files[target];
            let tree = parse(&self.files[input], edition);
            let result = comparison::check(&tree, Options::new(style_edition), expected);
            if !matches!(&result, Ok(c) if c.difference.is_none() && c.stable) {
                failures += 1;
                eprintln!("{input} ({year}, {style}) against {target}: {result:?}");
                continue;
            }
            if target == reference {
                counts.exact += 1;
            } else if expected == &self.files[reference] {
                return Err(io::Error::other(format!(
                    "stale correction for {input} ({year}, {style})"
                )));
            } else if matches!(
                input,
                "source/issue-3532.rs"
                    | "source/issue-3987/format_macro_bodies_true.rs"
                    | "source/issue_4037.rs"
                    | "source/issue-4603.rs"
                    | "source/issue-6985.rs"
                    | "source/try_blocks_heterogeneous.rs"
            ) {
                counts.comments += 1;
            } else {
                counts.compiler += 1;
            }
        }
        if failures != 0 {
            return Err(io::Error::other(format!("{failures} pinned profiles failed")));
        }
        Ok(counts)
    }
}
