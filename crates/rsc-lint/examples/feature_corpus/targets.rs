//! Replay the original driver targets. Use the compiler's active attribute ranges for each invocation.
//! The qualification capture contains only the two feature rules and the root file's attribute rows.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path},
};

use super::{
    CratePolicy, Limits, NEGATIVE, REDUNDANT, SourcePolicy, compare, edition, features, fields, level, parse, read,
    severity,
};

fn local(name: &str) -> bool {
    !name.is_empty() && Path::new(name).components().all(|c| matches!(c, Component::Normal(_)))
}

fn attributes(table: &str, root: &str, len: usize) -> Result<BTreeSet<(usize, usize)>, String> {
    let mut sites = BTreeSet::new();
    for line in table.lines() {
        let [kind, trace, _, _, _] = fields(line)?;
        // The first range is the attribute itself. Later ranges describe the expansion chain.
        let site = trace.split('|').next().unwrap_or_default();
        let mut parts = site.rsplitn(3, ':');
        let mut number = || {
            parts
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .ok_or("invalid attribute offset")
        };
        let end = number()?;
        let start = number()?;
        if kind != "attr" || parts.next() != Some(root) || start >= end || end > len {
            return Err(format!("invalid attribute in {root}: {site}"));
        }
        sites.insert((start, end));
    }
    Ok(sites)
}

pub(super) fn replay(base: &Path) -> Result<String, String> {
    let inputs = read(&base.join("selected.tsv"))?;
    let settings = read(&base.join("settings.tsv"))?;
    let reference = read(&base.join("expected.tsv"))?;
    let mut roots = BTreeMap::new();
    let mut packages = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for line in inputs.lines() {
        let row = fields::<17>(line)?;
        let [id, package, root, edition, ..] = row;
        if id.len() != 7
            || !id.bytes().all(|b| b.is_ascii_digit())
            || !ids.insert(id)
            || !local(package)
            || !local(root)
            || !matches!(row[6], "clippy.toml" | ".clippy.toml") && row[6] != root
        {
            return Err(format!("invalid or repeated invocation {id}"));
        }
        packages.insert(package);
        roots.entry((package, root, edition)).or_insert_with(Vec::new).push(row);
    }
    // Reject a truncated capture even when it lost only targets with no findings.
    if (packages.len(), roots.len(), ids.len()) != (568, 1622, 2207) {
        return Err("incomplete TC2 target capture".into());
    }
    let mut levels = BTreeMap::new();
    for line in settings.lines() {
        let [id, rule, initial, warnings, group] = fields(line)?;
        if group != "clippy::cargo" || warnings != "warn" || levels.insert((id, rule), initial).is_some() {
            return Err(format!("{id}: unsupported or repeated settings for {rule}"));
        }
    }
    let mut expected = BTreeMap::new();
    for line in reference.lines() {
        let row = fields::<7>(line)?;
        expected.entry(row[0]).or_insert_with(Vec::new).push(row);
    }

    let mut findings = [0usize; 2];
    let mut errors = 0;
    let mut bytes = 0;
    let mut unavailable = Vec::new();
    let mut resolved = [0usize; 2];
    let count = roots.len();
    for ((package, root, ed), units) in roots {
        let source = read(&base.join("roots").join(package).join(root))?;
        bytes += source.len();
        let tree = parse(source.as_bytes(), edition(ed)?);
        let directives = CratePolicy::read(&tree, Limits::default().work, |_| None)
            .map_err(|e| format!("{package}/{root}: {e:?}"))?;
        for row in units {
            let id = row[0];
            let facts = read(&base.join("sites").join(format!("{id}.tsv")))?;
            let active = attributes(&facts, root, source.len())?;
            let policy = SourcePolicy::read(&tree, 4_000_000, |r| active.contains(&(r.start, r.end)))
                .map_err(|e| format!("{id} {package}/{root}: {e:?}"))?;
            let names = features(row[16])?;
            let location = format!("{}:0:0", row[6]);
            let mut wanted = expected.remove(id).unwrap_or_default().into_iter();
            let mut complete = true;
            for (index, mode) in ["normal", "warn"].into_iter().enumerate() {
                let mut resolve = |name| {
                    let input = if mode == "warn" {
                        "warn"
                    } else {
                        levels
                            .remove(&(id, name))
                            .ok_or_else(|| format!("{id}: missing {name}"))?
                    };
                    level(input, name, &policy, directives.as_ref()).map_err(|e| format!("{id}: {e}"))
                };
                let (negative, first) = resolve(NEGATIVE)?;
                let (redundant, second) = resolve(REDUNDANT)?;
                resolved[index] += usize::from(first && second);
                complete &= first && second;
                for hit in compare(id, &names, negative, redundant)? {
                    let message = hit.to_string();
                    let severity = severity(hit.level)?;
                    let actual = [id, mode, hit.rule, severity, &message, &location, ""];
                    let next = wanted.next();
                    if next != Some(actual) {
                        return Err(format!("expected {next:?}, got {actual:?}"));
                    }
                    findings[usize::from(hit.rule == REDUNDANT)] += 1;
                    errors += usize::from(severity == "error");
                }
            }
            if let Some(row) = wanted.next() {
                return Err(format!("missing target diagnostic {row:?}"));
            }
            if !complete {
                unavailable.push(id);
            }
        }
    }
    if !levels.is_empty() || !expected.is_empty() || findings.contains(&0) || errors == 0 {
        return Err("unmatched target record or missing positive control".into());
    }
    let mut report = format!(
        "## Recorded target comparisons\n\n{} packages, {count} root parses, {bytes} bytes and {} invocations under two policies.\n\
         Grouped and isolated checks matched {} negative and {} redundant findings, including {errors} errors.\n\
         Without compiler inputs, both policies agreed on {} invocations.\n\
         Project settings resolved on {} invocations. Explicit warnings resolved on {} invocations.",
        packages.len(),
        ids.len(),
        findings[0],
        findings[1],
        ids.len() - unavailable.len(),
        resolved[0],
        resolved[1]
    );
    if !unavailable.is_empty() {
        use std::fmt::Write;
        write!(
            report,
            "\n\n<details><summary>Unresolved invocation IDs ({})</summary>\n\n{unavailable:?}\n\n</details>",
            unavailable.len()
        )
        .expect("writing to a string");
    }
    Ok(report)
}
