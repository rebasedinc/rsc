//! Rebuilds the lexical property transitions from Unicode 18.0.0.

use std::{ffi::OsString, fmt::Write as _, fs, io::Read as _, path::Path};

pub(super) fn generate(args: &[OsString]) -> Result<(), String> {
    let [directory] = args else {
        return Err("Usage: cargo xtask unicode UCD_DIRECTORY".into());
    };
    let mut flags = vec![0u8; 0x11_0000];
    for (name, header) in [
        ("DerivedCoreProperties.txt", "# DerivedCoreProperties-18.0.0.txt"),
        ("emoji-data.txt", "# Version: 18.0.0"),
    ] {
        let path = Path::new(directory).join(name);
        let mut input = String::new();
        fs::File::open(&path)
            .and_then(|f| f.take(2_000_001).read_to_string(&mut input))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if input.len() > 2_000_000 || !input.lines().take(16).any(|line| line == header) {
            return Err(format!("{name} must come from Unicode 18.0.0"));
        }
        for line in input.lines() {
            let fields = line.split('#').next().unwrap_or_default();
            let Some((range, property)) = fields.split_once(';') else {
                continue;
            };
            let bit = match (name, property.trim()) {
                ("DerivedCoreProperties.txt", "XID_Start") => 1,
                ("DerivedCoreProperties.txt", "XID_Continue") => 2,
                ("emoji-data.txt", "Emoji") => 4,
                _ => continue,
            };
            let range = range.trim();
            let (lo, hi) = range.split_once("..").unwrap_or((range, range));
            let parse = |s| usize::from_str_radix(s, 16).map_err(|e| format!("{name}: {e}"));
            let (lo, hi) = (parse(lo)?, parse(hi)?);
            let entries = flags
                .get_mut(lo..=hi)
                .filter(|r| !r.is_empty())
                .ok_or_else(|| format!("{name}: {range}"))?;
            for f in entries {
                *f |= bit;
            }
        }
    }
    let mut out = String::from(
        "//! Generated from Unicode 18.0.0 by \x60cargo xtask unicode\x60. See unicode/LICENSE.txt.\n\n#[rustfmt::skip]\npub(super) const EDGES: &[u32] = &[\n",
    );
    let mut previous = None;
    let mut column = 0;
    for (code, flag) in flags.into_iter().enumerate() {
        if previous == Some(flag) {
            continue;
        }
        previous = Some(flag);
        if column == 0 {
            out.push_str("    ");
        } else {
            out.push(' ');
        }
        write!(out, "0x{:x},", (code << 3) | usize::from(flag)).map_err(|e| e.to_string())?;
        column = (column + 1) % 10;
        if column == 0 {
            out.push('\n');
        }
    }
    if column != 0 {
        out.push('\n');
    }
    out.push_str("];\n");
    fs::write(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../crates/rsc-syntax/src/unicode_data.rs"),
        out,
    )
    .map_err(|e| e.to_string())
}
