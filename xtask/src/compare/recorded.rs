//! The driver side of the recorded probe crates.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Stdio,
};

use super::capture;

#[path = "../../../crates/rsc-lint/tests/fixtures/probes.rs"]
mod probes;

use probes::{Findings, Probe, Side};

const ROOT: &str = "crates/rsc-lint/tests/fixtures/probes";

/// The probes that select one of the rules, or all probes without rules.
pub(super) fn chosen(rules: &BTreeSet<&str>) -> Result<Vec<Probe>, String> {
    let mut probes = probes::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(ROOT))?;
    probes.retain(|probe| rules.is_empty() || selected(probe).any(|rule| rules.contains(rule)));
    Ok(probes)
}

/// Compare the driver side of each probe with its record. `write` records it.
pub(super) fn compare(channel: &str, probes: &[Probe], write: bool) -> Result<(), String> {
    let mut counts = BTreeMap::<String, [usize; 2]>::new();
    for probe in probes {
        let found = findings(channel, probe).map_err(|e| format!("{} {}: {e}", probe.path.display(), probe.edition))?;
        probe.check(Side::Driver, &found, write)?;
        let native = probe.saved(Side::Native)?;
        for (key, edits) in &found {
            let rule = key.1.split(' ').next().unwrap_or_default().to_owned();
            let row = counts.entry(rule).or_default();
            row[0] += 1;
            row[1] += usize::from(native.get(key) == Some(edits));
        }
    }
    let [all, same] = counts.values().fold([0, 0], |[a, b], [c, d]| [a + c, b + d]);
    eprintln!(
        "{channel} recorded probes: {} rules, {all} driver findings, {same} equal",
        counts.len()
    );
    Ok(())
}

/// The rules in the `#![warn(..)]` attributes of a probe crate. An attribute of an inner module starts no line.
pub(super) fn selected(probe: &Probe) -> impl Iterator<Item = &str> {
    probe
        .source
        .split("\n#![warn(")
        .skip(1)
        .filter_map(|rest| rest.split(")]").next())
        .flat_map(|list| list.split(','))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn findings(channel: &str, probe: &Probe) -> Result<Findings, String> {
    let mut child = crate::catalog::driver(channel)
        .env(
            "CLIPPY_CONF_DIR",
            probe.path.parent().ok_or("a probe without a directory")?,
        )
        .arg(format!("--edition={}", probe.edition))
        .args([
            "--crate-type=lib",
            "--emit=metadata=-",
            "--error-format=json",
            "-Aclippy::all",
        ])
        .arg(&probe.path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let pipe = child.stderr.take().ok_or("missing probe diagnostics")?;
    let (status, output) = capture("recorded probe", &mut child, pipe, 8 << 20)?;
    if !status.success() {
        let errors = output.lines().filter(|line| line.contains(r#","level":"error""#));
        return Err(format!("{status}\n{}", errors.collect::<Vec<_>>().join("\n")));
    }
    let mut found = Findings::new();
    let codes = [r#""code":{"code":"clippy::"#, r#""code":{"code":"unreachable_pub""#];
    for line in output
        .lines()
        .filter(|line| codes.iter().any(|code| line.contains(code)))
    {
        let (key, edits) = finding(probe, line).ok_or_else(|| format!("unreadable diagnostic {line}"))?;
        found.insert(key, edits);
    }
    Ok(found)
}

// The first primary span is the range of the finding. Each span with a replacement is an edit.
fn finding(probe: &Probe, line: &str) -> Option<<Findings as IntoIterator>::Item> {
    let value = |text: &'static str| move |part: &str| part.split_once(text).map(|(_, rest)| rest.to_owned());
    let message = literal(&value(r#""message":"#)(line)?)?.to_owned();
    let rule = literal(&value(r#""code":{"code":"#)(line)?)?
        .trim_matches('"')
        .to_owned();
    let file = probe.path.file_name()?.to_str()?;
    let mut place = None;
    let mut edits = Vec::new();
    let mut parts = line.split(r#""byte_start":"#);
    let mut before = parts.next()?;
    for part in parts {
        let (start, rest) = part.split_once(r#","byte_end":"#)?;
        let end = rest.split(',').next()?;
        let range = start.parse().ok()?..end.parse().ok()?;
        let local = before.trim_end_matches("\",").ends_with(file);
        before = part;
        let replacement = value(r#""suggested_replacement":"#)(part)?;
        if let Some(text) = literal(&replacement) {
            let mode = literal(&value(r#""suggestion_applicability":"#)(part)?)?
                .trim_matches('"')
                .to_owned();
            edits.push(probe.edit(range, &mode, text));
        } else if place.is_none() && local && part.contains(r#""is_primary":true"#) {
            place = Some(range);
        }
    }
    edits.sort();
    Some((probe.finding(place?, &rule, &message), edits))
}

// The string literal at the start of a JSON text, with its quotes.
fn literal(text: &str) -> Option<&str> {
    let body = text.strip_prefix('"')?;
    let mut escaped = false;
    let end = body.find(|c| {
        let ends = c == '"' && !escaped;
        escaped = c == '\\' && !escaped;
        ends
    })?;
    text.get(..end + 2)
}
