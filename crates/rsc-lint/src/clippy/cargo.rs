//! Compare one invoking crate with the Cargo lints. The host supplies validated manifest and resolver inputs.
//! A missing required input invalidates the comparison. Disabled rules need no corresponding input.

mod priority;

pub use priority::{LintSetting, Manifest};

use crate::Level;
use std::{
    collections::BTreeSet,
    fmt::{self, Write as _},
    ops::Range,
};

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
        let emit = |issue: FeatureName<'_>| {
            report(issue.rule, issue.level, &issue, Some(issue));
        };
        if let [(_, keys)] = members {
            // Equal keys are adjacent in one sorted member. Only a workspace needs a set across members.
            keys.chunk_by(|a, b| a == b)
                .flat_map(|run| feature_names(run[0], self.negative, self.redundant))
                .for_each(emit);
        } else {
            let keys = members.iter().flat_map(|(_, keys)| keys.iter().copied());
            workspace_features(keys, self.negative, self.redundant).for_each(emit);
        }
    }
}

/// Identical priorities can let Cargo apply a group after an individual setting.
pub const LINT_GROUPS_PRIORITY: &str = "clippy::lint_groups_priority";
/// An unrestricted registry requirement can select an incompatible release.
pub const WILDCARD_DEPENDENCIES: &str = "clippy::wildcard_dependencies";
/// Several versions of one dependency can increase the build cost and expose distinct types.
pub const MULTIPLE_CRATE_VERSIONS: &str = "clippy::multiple_crate_versions";

/// One declared dependency of the invoking package, including optional, build and development dependencies.
#[derive(Clone, Copy, Debug)]
pub struct Dependency<'a> {
    /// Original package name, even for a renamed dependency.
    pub name: &'a str,
    /// Cargo's normalized version requirement. An unconstrained requirement renders as `*`.
    pub requirement: &'a str,
    /// Cargo source identifier. A path has no identifier.
    pub source: Option<&'a str>,
}

/// A resolved package identity. Use the host's ordered semantic version type for `V`.
#[derive(Debug)]
pub struct Package<'a, V> {
    /// Package name from the resolver.
    pub name: &'a str,
    /// Resolved version in semantic order.
    pub version: V,
    /// Indices of the resolved dependencies with at least one normal edge from this package.
    pub normal: &'a [usize],
}

/// The resolution for the current compilation. Keep Cargo's target and feature selection.
#[derive(Debug)]
pub struct Resolution<'a, V> {
    /// Invoking package index.
    pub root: usize,
    /// Each distinct package identity has one slot.
    pub packages: &'a [Package<'a, V>],
    /// Package names from `allowed-duplicate-crates`.
    pub allowed: &'a BTreeSet<&'a str>,
}

/// A shared set of facts for the enabled Cargo rules. An empty slice records a known empty input.
#[derive(Debug)]
pub struct Inputs<'a, V> {
    /// Original declarations in one manifest.
    pub manifest: Option<Manifest<'a>>,
    /// Workspace members in Cargo order with sorted feature keys.
    pub members: Option<&'a [(PackageMetadata<'a>, &'a [&'a str])]>,
    /// Direct declarations of the invoking package in Cargo metadata order, before graph pruning.
    /// Select this package by identity. The first workspace member can have different dependencies.
    pub dependencies: Option<&'a [Dependency<'a>]>,
    /// Resolved graph for the version check only.
    pub resolution: Option<Resolution<'a, V>>,
}

/// A missing fact or an invalid reference prevents a complete comparison.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InputError {
    /// No validated manifest settings.
    Manifest,
    /// A key or value range does not select a complete nonempty string in this manifest.
    Range(Range<usize>),
    /// No workspace member metadata.
    Members,
    /// No direct dependency declarations.
    Dependencies,
    /// No dependency resolution.
    Resolution,
    /// No such package in this graph.
    Package(usize),
    /// The host could not format a resolved version.
    Version,
}

/// A comparison result. Only the priority rule uses manifest coordinates.
#[derive(Debug, Eq, PartialEq)]
pub struct CargoMatch {
    /// Canonical selector.
    pub rule: &'static str,
    /// Effective level at the invoking crate.
    pub level: Level,
    /// Primary manifest key or byte zero of the driver's configuration file or crate root.
    pub range: Range<usize>,
    /// Primary diagnostic text.
    pub message: String,
    /// Ordered secondary labels on this manifest.
    pub related: Vec<(Range<usize>, &'static str)>,
    /// Explanatory note, independent of the suggestion.
    pub note: Option<&'static str>,
    /// Manual advice.
    pub help: Option<String>,
    /// Proposed value range, applicability and replacement. Never authorizes a write.
    pub suggestion: Option<(Range<usize>, &'static str, String)>,
}

impl CargoMatch {
    fn new(rule: &'static str, level: Level, message: String) -> Self {
        Self {
            rule,
            level,
            message,
            range: 0..0,
            related: Vec::new(),
            note: None,
            help: None,
            suggestion: None,
        }
    }
}

/// The six effective levels and the package publication setting for one driver invocation.
#[derive(Clone, Copy, Debug)]
pub struct CargoChecks {
    /// Package metadata and the two feature-name rules.
    pub packages: CargoPolicy,
    /// Effective level of [`LINT_GROUPS_PRIORITY`].
    pub priority: Level,
    /// Effective level of [`WILDCARD_DEPENDENCIES`].
    pub wildcard: Level,
    /// Effective level of [`MULTIPLE_CRATE_VERSIONS`].
    pub versions: Level,
}

impl CargoChecks {
    /// Compare the selected rules in driver order. Share each input across all enabled checks.
    ///
    /// # Errors
    /// Reject missing inputs, invalid ranges, broken graph references or a version that the host cannot format.
    pub fn check<V: Ord + fmt::Display>(self, inputs: &Inputs<'_, V>) -> Result<Vec<CargoMatch>, InputError> {
        let mut hits = Vec::new();
        if self.priority != Level::Allow {
            inputs
                .manifest
                .ok_or(InputError::Manifest)?
                .check(self.priority, &mut hits)?;
        }
        let p = self.packages;
        if [p.metadata, p.negative, p.redundant].iter().any(|&l| l != Level::Allow) {
            p.visit(
                inputs.members.ok_or(InputError::Members)?,
                |name, level, message, feature| {
                    let mut hit = CargoMatch::new(name, level, message.to_string());
                    hit.help = feature.map(FeatureName::help);
                    hits.push(hit);
                },
            );
        }
        if self.wildcard != Level::Allow {
            let mut seen = BTreeSet::new();
            for dep in inputs.dependencies.ok_or(InputError::Dependencies)? {
                if dep.requirement == "*"
                    && dep.source.is_some_and(|source| !source.starts_with("git+"))
                    && seen.insert(dep.name)
                {
                    hits.push(CargoMatch::new(
                        WILDCARD_DEPENDENCIES,
                        self.wildcard,
                        format!("wildcard dependency for `{}`", dep.name),
                    ));
                }
            }
        }
        if self.versions != Level::Allow {
            inputs
                .resolution
                .as_ref()
                .ok_or(InputError::Resolution)?
                .check(self.versions, &mut hits)?;
        }
        Ok(hits)
    }
}

impl<V: Ord + fmt::Display> Resolution<'_, V> {
    fn check(&self, level: Level, hits: &mut Vec<CargoMatch>) -> Result<(), InputError> {
        // Mark on insertion. At most one entry per package can enter the stack, even with shared paths.
        let root = self.packages.get(self.root).ok_or(InputError::Package(self.root))?;
        if root.normal.is_empty() {
            return Ok(());
        }
        let mut seen = vec![false; self.packages.len()];
        seen[self.root] = true;
        let mut pending = vec![self.root];
        let mut reachable = Vec::new();
        while let Some(index) = pending.pop() {
            let package = &self.packages[index];
            if index != self.root && !self.allowed.contains(package.name) {
                reachable.push((package.name, &package.version));
            }
            for &id in package.normal {
                let visited = seen.get_mut(id).ok_or(InputError::Package(id))?;
                if !*visited {
                    *visited = true;
                    pending.push(id);
                }
            }
        }
        reachable.sort_unstable();
        reachable.dedup();
        for versions in reachable.chunk_by(|a, b| a.0 == b.0) {
            if versions.len() > 1 {
                let name = versions[0].0;
                let mut message = format!("multiple versions for dependency `{name}`: ");
                for (index, (_, version)) in versions.iter().enumerate() {
                    if index != 0 {
                        message.push_str(", ");
                    }
                    write!(message, "{version}").map_err(|_| InputError::Version)?;
                }
                hits.push(CargoMatch::new(MULTIPLE_CRATE_VERSIONS, level, message));
            }
        }
        Ok(())
    }
}
