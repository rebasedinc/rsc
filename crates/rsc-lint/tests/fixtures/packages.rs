//! Literal findings for an offline Cargo project. The driver and the candidate use the same expectations.

use super::spelling::Finding;
use std::ops::Range;

pub(super) const MANIFEST: &str = r#"[package]
name = "tc2-attrs-next"
version = "0.1.0"
edition = "2024"
[features]
no-std = []
use-serde-support = []
[lints.clippy]
all = "warn"
needless_return = "allow"
[dependencies]
a = {package = "tc2-widgets", path = "../one"}
b = {package = "tc2-widgets", path = "../two"}
tc2-local-widget = "*"
[patch.crates-io]
tc2-local-widget = {path = "../patch"}
"#;

pub(super) const LABELS: [(Range<usize>, &str); 2] = [
    (136..142, "has an implicit priority of 0"),
    (143..158, "has the same priority as this lint"),
];
pub(super) const NOTE: &str = "the order of the lints in the table is ignored by Cargo";

pub(super) fn expected() -> Vec<Finding> {
    let root = |rule, message: String, help: Option<&str>| Finding {
        range: 0..0,
        rule,
        message,
        advice: help.map(|s| ("help", s.to_owned())),
        related: None,
        edits: Vec::new(),
    };
    let mut hits = vec![Finding {
        range: 130..133,
        rule: "clippy::lint_groups_priority",
        message: "lint group `all` has the same priority (0) as a lint".into(),
        advice: Some((
            "help",
            "to have lints override the group, set `all` to a lower priority".into(),
        )),
        related: None,
        edits: vec![(
            136..142,
            "MaybeIncorrect",
            r#"{ level = "warn", priority = -1 }"#.into(),
        )],
    }];
    for field in [
        "package.description",
        "either package.license or package.license_file",
        "package.repository",
        "package.keywords",
        "package.categories",
    ] {
        hits.push(root(
            "clippy::cargo_common_metadata",
            format!("package `tc2-attrs-next` is missing `{field}` metadata"),
            None,
        ));
    }
    hits.extend([
        root(
            "clippy::negative_feature_names",
            r#"the "no-" prefix in the feature name "no-std" is negative"#.into(),
            Some(r#"consider renaming the feature to "std", but make sure the feature adds functionality"#),
        ),
        root(
            "clippy::redundant_feature_names",
            r#"the "use-" prefix in the feature name "use-serde-support" is redundant"#.into(),
            Some(r#"consider renaming the feature to "serde-support""#),
        ),
        root(
            "clippy::redundant_feature_names",
            r#"the "-support" suffix in the feature name "use-serde-support" is redundant"#.into(),
            Some(r#"consider renaming the feature to "use-serde""#),
        ),
        root(
            "clippy::wildcard_dependencies",
            "wildcard dependency for `tc2-local-widget`".into(),
            None,
        ),
        root(
            "clippy::multiple_crate_versions",
            "multiple versions for dependency `tc2-widgets`: 1.0.0, 2.0.0".into(),
            None,
        ),
    ]);
    hits
}
