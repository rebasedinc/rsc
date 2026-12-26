//! The rules of the pinned Clippy on the syntax, the names and the types of a crate.
//!
//! [`verified::check_crate`] runs them. A finding is evidence for a comparison and replaces no result of the driver.

mod cargo;
pub mod config;
mod policy;
pub mod verified;

pub use cargo::{FeatureName, NEGATIVE_FEATURE_NAMES, REDUNDANT_FEATURE_NAMES, feature_names, workspace_features};
pub use policy::{CrateLevel, CratePolicy, Decision, LevelLimit, RulePolicy, SourcePolicy};
