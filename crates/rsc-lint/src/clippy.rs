//! Native predicates for comparison with Clippy. They have no effect on the active registry.
//!
//! The caller supplies the effective levels after configuration and source suppressions.
//! A candidate is evidence for a comparison. It never authorizes an edit or replaces a driver result.

pub mod cargo;
pub mod config;
mod formatting;
mod iteration;
mod methods;
mod numeric;
mod patterns;
mod policy;
mod precedence;
mod raw;
mod source;

pub use cargo::{
    CARGO_COMMON_METADATA, CargoPolicy, FeatureName, NEGATIVE_FEATURE_NAMES, PackageMetadata, REDUNDANT_FEATURE_NAMES,
    feature_names, workspace_features,
};
pub use formatting::{FormattingMatch, formatting};
pub use iteration::{IteratorMatch, iterator_call};
pub use methods::{
    ElementAccess, GET_FIRST, GET_LAST_WITH_LEN, ITER_NEXT_SLICE, MethodEdit, element_access, get_first, method_edit,
};
pub use numeric::{NumericMatch, NumericOptions};
pub use patterns::{PatternChecks, PatternMatch, REST_PATTERN_ACCESSIBLE_FIELD};
pub use policy::{AttributeMatch, CrateLevel, CratePolicy, Decision, LevelLimit, RulePolicy, SourcePolicy};
pub use precedence::{PrecedenceMatch, precedence};
pub use raw::{NEEDLESS_RAW_STRINGS, RawStringMatch, raw_string};
pub use source::{
    AttributeChecks, ItemError, ItemMatch, ItemOrigin, SINGLE_COMPONENT_PATH_IMPORTS, SourceChecks, SourceItem,
    SourceMatch, expressions, import_deletions, types, verified,
};

use rsc_syntax::{NodeKind as N, SyntaxNode};

fn binary(node: SyntaxNode<'_>) -> Option<[SyntaxNode<'_>; 3]> {
    let mut children = node.child_nodes().filter(|n| n.kind() != N::Attribute);
    let left = children.next()?;
    let op = children.next()?;
    let right = children.next()?;
    (op.kind() == N::Operator && children.next().is_none()).then_some([left, op, right])
}
