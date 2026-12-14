//! Compare the priorities in each Cargo lint table independently.

use super::{CargoMatch, InputError, LINT_GROUPS_PRIORITY, Level};
use std::{collections::BTreeMap, ops::Range};

/// One validated Cargo setting. The host resolves the name in the namespace of the pinned compiler.
#[derive(Debug)]
pub struct LintSetting<'a> {
    /// Decoded setting name.
    pub name: &'a str,
    /// The compiler registers this name as a group for this table.
    pub group: bool,
    /// Declared level.
    pub level: Level,
    /// An absent priority defaults to zero. Only an absent priority gets an implicit priority label.
    pub priority: Option<i8>,
    /// Full key in the manifest, including quotes.
    pub key: Range<usize>,
    /// Original value in the manifest.
    pub value: Range<usize>,
}

/// The lint tables and their original byte source. Supply each table in declaration order.
#[derive(Clone, Copy, Debug)]
pub struct Manifest<'a> {
    /// Original manifest text.
    pub source: &'a str,
    /// Settings in the rust table.
    pub rust: &'a [LintSetting<'a>],
    /// Settings in the clippy table.
    pub clippy: &'a [LintSetting<'a>],
}

impl Manifest<'_> {
    pub(super) fn check(self, level: Level, hits: &mut Vec<CargoMatch>) -> Result<(), InputError> {
        let checked = |range: &Range<usize>| {
            self.source
                .get(range.clone())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| InputError::Range(range.clone()))
        };
        for table in [self.rust, self.clippy] {
            // The warnings setting adjusts warning levels after individual lint selection.
            let mut groups = table
                .iter()
                .filter(|lint| lint.group && lint.name != "warnings")
                .peekable();
            let has_groups = groups.peek().is_some();
            // Keep the last two distinct levels. Each group needs the last individual with a different level.
            let mut individuals = BTreeMap::new();
            for lint in table {
                checked(&lint.key)?;
                checked(&lint.value)?;
                if has_groups && !lint.group && lint.name != "warnings" {
                    let (last, other) = individuals.entry(lint.priority.unwrap_or(0)).or_insert((lint, None));
                    if last.level != lint.level {
                        *other = Some(*last);
                    }
                    *last = lint;
                }
            }
            for group in groups {
                let Some(&(last, other)) = individuals.get(&group.priority.unwrap_or(0)) else {
                    continue;
                };
                if let Some(lint) = if last.level == group.level { other } else { Some(last) } {
                    hits.push(group.conflict(lint, level, checked(&group.value)?));
                }
            }
        }
        Ok(())
    }
}

impl LintSetting<'_> {
    fn conflict(&self, lint: &Self, level: Level, value: &str) -> CargoMatch {
        let name = self.name;
        let priority = self.priority.unwrap_or(0);
        let message = format!("lint group `{name}` has the same priority ({priority}) as a lint");
        let mut hit = CargoMatch::new(LINT_GROUPS_PRIORITY, level, message);
        hit.range = self.key.clone();
        if self.priority.is_none() {
            hit.related.push((self.value.clone(), "has an implicit priority of 0"));
        }
        hit.related
            .push((lint.key.clone(), "has the same priority as this lint"));
        hit.note = Some("the order of the lints in the table is ignored by Cargo");
        if let Some(lower) = priority.checked_sub(1).filter(|_| simple_value(value)) {
            let setting = match self.level {
                Level::Allow => "allow",
                Level::Warn => "warn",
                Level::Deny => "deny",
                Level::Forbid => "forbid",
            };
            hit.help = Some(format!(
                "to have lints override the group, set `{name}` to a lower priority"
            ));
            hit.suggestion = Some((
                self.value.clone(),
                "MaybeIncorrect",
                format!(r#"{{ level = "{setting}", priority = {lower} }}"#),
            ));
        }
        hit
    }
}

// Only replace a validated string or a simple inline table. Preserve headers, reasons and comments.
fn simple_value(value: &str) -> bool {
    if value.starts_with(['"', '\'']) {
        return true;
    }
    value
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .is_some_and(|fields| {
            !fields.contains('#')
                && fields.split(',').all(|field| {
                    field
                        .split_once('=')
                        .is_some_and(|(key, _)| matches!(key.trim(), "level" | "priority"))
                })
        })
}
