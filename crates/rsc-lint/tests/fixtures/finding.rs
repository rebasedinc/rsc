//! A finding that a person wrote from the answer of the pinned driver.

use std::ops::Range;

pub(super) const MACHINE: &str = "MachineApplicable";
pub(super) const REVIEW: &str = "MaybeIncorrect";
pub(super) const UNSPECIFIED: &str = "Unspecified";
pub(super) const PLACEHOLDERS: &str = "HasPlaceholders";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Finding {
    pub range: Range<usize>,
    pub rule: &'static str,
    pub message: String,
    pub edits: Vec<(Range<usize>, &'static str, String)>,
}
