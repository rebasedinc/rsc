//! The findings of the pinned driver on the feature names of an offline Cargo project.

use super::spelling::Finding;

pub(super) const MANIFEST: &str = r#"[package]
name = "tc2-attrs-next"
version = "0.1.0"
edition = "2024"
[features]
no-std = []
use-serde-support = []
"#;

pub(super) fn expected() -> Vec<Finding> {
    [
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
    ]
    .map(|(rule, message, help)| Finding {
        range: 0..0,
        rule,
        message: message.to_owned(),
        advice: Some(("help", help.to_owned())),
        related: None,
        edits: Vec::new(),
    })
    .into()
}
