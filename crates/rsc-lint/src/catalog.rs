//! Discover rule identities independently of which evaluator owns a check.
//! The pinned Clippy inventory never adds a predicate to the active structural rules.

mod pinned;

use crate::{Level, Rules, definition::NATIVE_DEFAULT};

/// Rust toolchain that supplied the Clippy catalog.
pub const CHANNEL: &str = pinned::CHANNEL;

/// What the pinned driver reports for an old Clippy selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Current name. An unqualified target belongs to rustc and cannot select a Clippy rule.
    Renamed(&'static str),
    /// The driver no longer runs this check. Keep its reason for the project diagnostic.
    Removed(&'static str),
}

/// Look up a normalized historical selector. An unknown name has no migration.
#[must_use]
pub fn clippy_change(name: &str) -> Option<Change> {
    pinned::change(name)
}

/// The evaluator responsible for the verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// Structural checks in rsc, including workspace definitions.
    Native,
    /// The reference driver still owns this rule.
    Clippy,
}

/// One rule before the host applies project settings and source attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    /// The unique qualified name, with underscores.
    pub name: &'a str,
    /// Level before project or source settings.
    pub default: Level,
    /// The driver's explanation or the native rule message.
    pub description: &'a str,
    /// Canonical groups in name order. Overlapping groups share one entry.
    pub groups: &'static [&'static str],
    /// The current evaluator, independent of comparison progress.
    pub provider: Provider,
}

impl<'a> Entry<'a> {
    /// The pinned group alias and historical spellings that still select a Clippy rule.
    pub fn aliases(self) -> impl Iterator<Item = &'a str> {
        self.groups
            .contains(&"clippy::default")
            .then_some("clippy::all")
            .into_iter()
            .chain(pinned::aliases(self.name).iter().copied())
    }

    /// All project selectors for this identity, including the rule itself.
    pub fn selectors(self) -> impl Iterator<Item = &'a str> {
        std::iter::once(self.name)
            .chain(self.groups.iter().copied())
            .chain(self.aliases())
    }
}

/// Find a pinned Clippy rule by canonical name. Groups never have their own verdict.
pub fn clippy(name: &str) -> Option<Entry<'static>> {
    rule(name.strip_prefix(CLIPPY)?)
}

const CLIPPY: &str = "clippy::";

/// Find a pinned Clippy rule by its name below `clippy::`.
pub(crate) fn rule(name: &str) -> Option<Entry<'static>> {
    let index = pinned::RULES.binary_search_by_key(&Some(name), |entry| entry.name.strip_prefix(CLIPPY));
    index.ok().map(|index| pinned::RULES[index])
}

/// Whether each row names a pinned Clippy rule, in the order of the catalog. A table by rule name can check itself with
/// this function when it compiles.
pub(crate) const fn listed(rows: &[(&str, u32, u32)]) -> bool {
    let (mut row, mut rule) = (0, 0);
    while row < rows.len() && rule < pinned::RULES.len() {
        let (a, b) = (rows[row].0.as_bytes(), pinned::RULES[rule].name.as_bytes());
        let mut i = 0;
        while i < a.len() && i < b.len() && a[i] == b[i] {
            i += 1;
        }
        if i == a.len() && i == b.len() {
            row += 1;
        }
        rule += 1;
    }
    row == rows.len()
}

impl<'a> Rules<'a> {
    /// List the selected definitions, including disabled rules, followed by the pinned driver inventory.
    /// The returned entries borrow only the original definitions.
    pub fn catalog(&self) -> impl Iterator<Item = Entry<'a>> {
        self.iter()
            .map(|rule| Entry {
                name: rule.name,
                default: NATIVE_DEFAULT,
                description: rule.message,
                groups: &[],
                provider: Provider::Native,
            })
            .chain(pinned::RULES.iter().copied())
    }
}
