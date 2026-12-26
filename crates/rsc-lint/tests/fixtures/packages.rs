//! The findings of the pinned driver on the feature names of an offline Cargo project.

use super::finding::Finding;

pub(super) const MANIFEST: &str = r#"[package]
name = "tc2-attrs-next"
version = "0.1.0"
edition = "2024"
[features]
no-std = []
use-serde-support = []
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

pub(super) fn expected() -> Vec<Finding> {
    ROWS.map(|(rule, message, _)| Finding {
        range: 0..0,
        rule,
        message: message.to_owned(),
        edits: Vec::new(),
    })
    .into()
}

pub(super) fn help(hit: &Finding) -> &'static str {
    let row = ROWS.iter().find(|row| row.1 == hit.message);
    row.map_or("", |row| row.2)
}
