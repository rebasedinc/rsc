//! The findings of the pinned driver on an offline Cargo project.

use super::{
    corpus::warning,
    finding::{Finding, REVIEW},
};

pub(super) const MANIFEST: &str = r#"[package]
name = "tc2-attrs-next"
version = "0.1.0"
edition = "2024"
description = "Feature selection"
license = "MIT"
keywords = ["test"]
categories = ["testing"]
readme = false
[features]
no-std = []
use-serde-support = []
[dependencies]
dep = "*"
old = { package = "dep", path = "old" }
[patch.crates-io]
dep = { path = "new" }
[lints.clippy]
all = "warn"
dbg_macro = "deny"
"#;

// The rule, the message and the advice of each finding.
const ROWS: [(&str, &str, &str); 3] = [
    (
        "clippy::negative_feature_names",
        r#"the "no-" prefix in the feature name "no-std" is negative"#,
        r#"consider renaming the feature to "std", but make sure the feature adds functionality"#,
    ),
    (
        "clippy::redundant_feature_names",
        r#"the "use-" prefix in the feature name "use-serde-support" is redundant"#,
        r#"consider renaming the feature to "serde-support""#,
    ),
    (
        "clippy::redundant_feature_names",
        r#"the "-support" suffix in the feature name "use-serde-support" is redundant"#,
        r#"consider renaming the feature to "use-serde""#,
    ),
];

pub(super) fn expected(native: bool) -> Vec<Finding> {
    // The native feature check receives names, without the manifest or the dependency graph.
    let mut hits = Vec::new();
    if !native {
        hits.push(warning(
            "clippy::lint_groups_priority",
            346..349,
            "lint group `all` has the same priority (0) as a lint",
            &[(352..358, REVIEW, r#"{ level = "warn", priority = -1 }"#)],
        ));
        hits.push(warning(
            "clippy::cargo_common_metadata",
            0..0,
            "package `tc2-attrs-next` is missing `package.repository` metadata",
            &[],
        ));
    }
    hits.extend(ROWS.map(|(rule, message, _)| warning(rule, 0..0, message, &[])));
    if !native {
        hits.push(warning(
            "clippy::wildcard_dependencies",
            0..0,
            "wildcard dependency for `dep`",
            &[],
        ));
        hits.push(warning(
            "clippy::multiple_crate_versions",
            0..0,
            "multiple versions for dependency `dep`: 1.0.0, 2.0.0",
            &[],
        ));
    }
    hits
}

pub(super) fn help(hit: &Finding) -> Option<&'static str> {
    ROWS.iter()
        .find(|row| row.0 == hit.rule && row.1 == hit.message)
        .map(|row| row.2)
}
