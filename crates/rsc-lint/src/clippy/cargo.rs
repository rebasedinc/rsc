//! The two Clippy rules on the names of Cargo features. The host supplies the resolved keys.

use crate::Level;
use std::{collections::BTreeSet, fmt};

/// Clippy's check for features that turn functionality off.
pub const NEGATIVE_FEATURE_NAMES: &str = "clippy::negative_feature_names";
/// Clippy's check for a redundant feature name prefix or suffix.
pub const REDUNDANT_FEATURE_NAMES: &str = "clippy::redundant_feature_names";

/// One part of a Cargo feature name. Clippy uses byte zero of the project configuration or, without one, the crate root.
/// A manifest link can use the original feature name. A rename requires manual review.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeatureName<'a> {
    /// The Clippy rule that matched.
    pub rule: &'static str,
    /// The effective level at the crate root.
    pub level: Level,
    /// The complete feature name, including the reported part.
    pub name: &'a str,
    /// The part of the name that Clippy suggests keeping.
    pub suggested: &'a str,
    part: &'static str,
    suffix: bool,
}

impl FeatureName<'_> {
    /// Give the user manual advice. A rename can break downstream feature selections.
    #[must_use]
    pub fn help(self) -> String {
        let caution = if self.rule == NEGATIVE_FEATURE_NAMES {
            ", but make sure the feature adds functionality"
        } else {
            ""
        };
        format!("consider renaming the feature to \"{}\"{caution}", self.suggested)
    }
}

impl fmt::Display for FeatureName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let position = if self.suffix { "suffix" } else { "prefix" };
        let issue = if self.rule == NEGATIVE_FEATURE_NAMES {
            "negative"
        } else {
            "redundant"
        };
        write!(
            f,
            "the {:?} {position} in the feature name {:?} is {issue}",
            self.part, self.name
        )
    }
}

/// Check one validated Cargo feature key. Include implicit optional dependencies in the caller's keys.
/// Both levels default to [`Level::Allow`]. Pass names in Cargo key order for a package comparison.
/// The iterator borrows its input and returns at most two findings, prefix first.
pub fn feature_names(name: &str, negative: Level, redundant: Level) -> impl Iterator<Item = FeatureName<'_>> {
    [
        (
            NEGATIVE_FEATURE_NAMES,
            negative,
            false,
            ["no-", "no_", "not-", "not_"].as_slice(),
        ),
        (
            REDUNDANT_FEATURE_NAMES,
            redundant,
            false,
            &["use-", "use_", "with-", "with_"],
        ),
        (REDUNDANT_FEATURE_NAMES, redundant, true, &["-support", "_support"]),
    ]
    .into_iter()
    .filter(|(_, level, _, _)| *level != Level::Allow)
    .filter_map(move |(rule, level, suffix, parts)| {
        parts.iter().find_map(|&part| {
            let suggested = if suffix {
                name.strip_suffix(part)
            } else {
                name.strip_prefix(part)
            }?;
            (!suggested.is_empty()).then_some(FeatureName {
                rule,
                level,
                name,
                suggested,
                part,
                suffix,
            })
        })
    })
}

/// Visit each matching affix once per invocation. The first member with a given key owns the match.
/// Supply the resolved keys in member order. Sort each member's keys before joining the sequences.
pub fn workspace_features<'a>(
    keys: impl Iterator<Item = &'a str>,
    negative: Level,
    redundant: Level,
) -> impl Iterator<Item = FeatureName<'a>> {
    let mut seen = BTreeSet::new();
    keys.flat_map(move |key| feature_names(key, negative, redundant))
        .filter(move |issue| seen.insert((issue.name, issue.suffix)))
}
