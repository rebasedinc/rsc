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
