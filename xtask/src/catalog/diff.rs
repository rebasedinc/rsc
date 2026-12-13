//! Compare both tables by spelling. Only a checked registration can establish a rename.

use std::{collections::BTreeMap, io::Write};

use super::help::Lint;

/// Stream at most four lines per spelling from the two bounded driver captures.
pub(super) fn report(
    before: &BTreeMap<String, Lint<'_>>,
    after: &BTreeMap<String, Lint<'_>>,
    mut out: impl Write,
) -> std::io::Result<bool> {
    let mut removed = 0;
    let mut added = 0;
    let mut changed = 0;
    for (name, old) in before {
        match after.get(name) {
            Some(new) if new == old => {}
            Some(new) => {
                changed += 1;
                writeln!(out, "~ {name}")?;
                if old.level != new.level {
                    writeln!(out, "  default {} -> {}", old.level, new.level)?;
                }
                if old.groups != new.groups {
                    writeln!(out, "  groups {:?} -> {:?}", old.groups, new.groups)?;
                }
                if old.description != new.description {
                    writeln!(out, "  description {:?} -> {:?}", old.description, new.description)?;
                }
            }
            None => {
                removed += 1;
                writeln!(out, "- {name} {} {:?} {:?}", old.level, old.groups, old.description)?;
            }
        }
    }
    for (name, new) in after {
        if !before.contains_key(name) {
            added += 1;
            writeln!(out, "+ {name} {} {:?} {:?}", new.level, new.groups, new.description)?;
        }
    }
    writeln!(
        out,
        "{removed} previous only, {added} candidate only, {changed} changed"
    )?;
    Ok(removed + added + changed != 0)
}

/// Never infer a move from partial data. The driver for each revision must confirm every registered name.
pub(super) fn modules(
    previous: (&BTreeMap<String, Lint<'_>>, &str),
    candidate: (&BTreeMap<String, Lint<'_>>, &str),
    mut out: impl Write,
) -> Result<bool, String> {
    let before = super::help::declarations(previous.1)?;
    let after = super::help::declarations(candidate.1)?;
    for (side, driver, source) in [("previous", previous.0, &before), ("candidate", candidate.0, &after)] {
        if let Some(name) = driver.keys().find(|k| !source.contains_key(*k)) {
            return Err(format!("{side} source lacks {name}"));
        }
        if let Some(name) = source.keys().find(|k| !driver.contains_key(*k)) {
            return Err(format!("{side} driver lacks {name}"));
        }
    }
    let mut moved = 0;
    for (rule, old) in &before {
        if let Some(new) = after.get(rule)
            && new != old
        {
            writeln!(out, "  {rule} module {old} -> {new}").map_err(|e| e.to_string())?;
            moved += 1;
        }
    }
    writeln!(
        out,
        "{} previous registrations, {} candidate registrations, {moved} module moves",
        before.len(),
        after.len()
    )
    .map_err(|e| e.to_string())?;
    Ok(moved != 0)
}
