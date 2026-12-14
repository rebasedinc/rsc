//! Compare package fields and feature names in Cargo order. The host supplies resolved workspace inputs.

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

/// The rule for package metadata that helps users select a crate.
pub const CARGO_COMMON_METADATA: &str = "clippy::cargo_common_metadata";

/// Cargo's resolved package fields. Use empty values for absent fields.
#[derive(Clone, Copy, Debug)]
pub struct PackageMetadata<'a> {
    /// The package name, without its version.
    pub name: &'a str,
    /// Whether Cargo permits publication to any registry.
    pub publish: bool,
    /// The package description.
    pub description: &'a str,
    /// The license expression.
    pub license: &'a str,
    /// The path to the license file.
    pub license_file: &'a str,
    /// The repository URL.
    pub repository: &'a str,
    /// The package search terms.
    pub keywords: &'a [&'a str],
    /// The package categories.
    pub categories: &'a [&'a str],
}

impl PackageMetadata<'_> {
    /// Check one package at the crate root. The Clippy setting `cargo-ignore-publish` defaults to false.
    /// Clippy accepts a license expression or a license file. Each list needs one nonempty entry.
    pub fn missing(&self, ignore_publish: bool) -> impl Iterator<Item = impl fmt::Display> {
        let name = self.name;
        let enabled = self.publish || ignore_publish;
        [
            ("package.description", self.description.is_empty()),
            (
                "either package.license or package.license_file",
                self.license.is_empty() && self.license_file.is_empty(),
            ),
            ("package.repository", self.repository.is_empty()),
            (
                "package.keywords",
                enabled && self.keywords.iter().all(|s| s.is_empty()),
            ),
            (
                "package.categories",
                enabled && self.categories.iter().all(|s| s.is_empty()),
            ),
        ]
        .into_iter()
        .filter(move |(_, missing)| enabled && *missing)
        .map(move |(field, _)| fmt::from_fn(move |f| write!(f, "package `{name}` is missing `{field}` metadata")))
    }
}

/// The effective package rules for one invocation. All three rules default to allow.
#[derive(Clone, Copy, Debug)]
pub struct CargoPolicy {
    /// The level of `cargo_common_metadata`.
    pub metadata: Level,
    /// The level of `negative_feature_names`.
    pub negative: Level,
    /// The level of `redundant_feature_names`.
    pub redundant: Level,
    /// The configuration option `cargo-ignore-publish`.
    pub ignore_publish: bool,
}

impl CargoPolicy {
    /// Compare all members in Cargo metadata order. Supply each member's sorted feature keys, including implicit features.
    /// Two members with the same key share the feature diagnostic at the crate root.
    pub fn check(
        self,
        members: &[(PackageMetadata<'_>, &[&str])],
        mut report: impl FnMut(&'static str, Level, &dyn fmt::Display),
    ) {
        self.visit(members, |name, level, message, _| report(name, level, message));
    }

    fn visit(
        self,
        members: &[(PackageMetadata<'_>, &[&str])],
        mut report: impl FnMut(&'static str, Level, &dyn fmt::Display, Option<FeatureName<'_>>),
    ) {
        if self.metadata != Level::Allow {
            for (package, _) in members {
                for message in package.missing(self.ignore_publish) {
                    report(CARGO_COMMON_METADATA, self.metadata, &message, None);
                }
            }
        }
        if self.negative == Level::Allow && self.redundant == Level::Allow {
            return;
        }
        let keys = members.iter().flat_map(|(_, keys)| keys.iter().copied());
        for issue in workspace_features(keys, self.negative, self.redundant) {
            report(issue.rule, issue.level, &issue, Some(issue));
        }
    }
}
