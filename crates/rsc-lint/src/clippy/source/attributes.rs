//! Compare authored attributes during the policy walk. Configuration checks see the original predicates.
//! Resolve each result against the completed policy before accepting it.

mod arguments;
mod configuration;
mod deprecated;
mod items;

use super::{Change, SourceMatch};
use crate::{CheckError, attribute::Meta, clippy::SourcePolicy};
use rsc_syntax::{NodeKind, SyntaxNode, SyntaxTree};
use std::{borrow::Cow, ops::Range};

const RESTRICTION: &str = "clippy::blanket_clippy_restriction_lints";
const NOTE: &str = "clippy::deprecated_attributes_without_note";
const SINCE: &str = "clippy::deprecated_attributes_without_since";
const VERSION: &str = "clippy::deprecated_semver";
const RUSTFMT: &str = "clippy::deprecated_cfg_attr";
const FEATURE: &str = "clippy::deprecated_clippy_cfg_attr";
const REDUNDANT: &str = "clippy::unnecessary_clippy_cfg";
const MINIMAL: &str = "clippy::non_minimal_cfg";
const NOT_TEST: &str = "clippy::cfg_not_test";
const DUPLICATE: &str = "clippy::duplicated_attributes";
const IGNORE: &str = "clippy::ignore_without_reason";
const PANIC: &str = "clippy::should_panic_without_expect";
const MIXED: &str = "clippy::mixed_attributes_style";
const IMPORT: &str = "clippy::useless_attribute";
const PACKED: &str = "clippy::repr_packed_without_abi";
const INLINE: &str = "clippy::inline_always";
const ALLOW: &str = "clippy::allow_attributes";
const REASON: &str = "clippy::allow_attributes_without_reason";

/// Predicates for one selection of attribute rules. The same selection can check several files.
#[derive(Debug)]
pub struct AttributeChecks {
    allow: bool,
    reason: bool,
    restriction: bool,
    note: bool,
    since: bool,
    version: bool,
    rustfmt: bool,
    feature: bool,
    redundant: bool,
    minimal: bool,
    not_test: bool,
    duplicate: bool,
    ignore: bool,
    panic: bool,
    mixed: bool,
    import: bool,
    packed: bool,
    inline: bool,
}

impl AttributeChecks {
    /// Select each required rule once. Include rules that can become active under local directives.
    pub fn new(include: impl Fn(&'static str) -> bool) -> Self {
        Self {
            allow: include(ALLOW),
            reason: include(REASON),
            restriction: include(RESTRICTION),
            note: include(NOTE),
            since: include(SINCE),
            version: include(VERSION),
            rustfmt: include(RUSTFMT),
            feature: include(FEATURE),
            redundant: include(REDUNDANT),
            minimal: include(MINIMAL),
            not_test: include(NOT_TEST),
            duplicate: include(DUPLICATE),
            ignore: include(IGNORE),
            panic: include(PANIC),
            mixed: include(MIXED),
            import: include(IMPORT),
            packed: include(PACKED),
            inline: include(INLINE),
        }
    }

    /// Index policy and compare one compiler-validated file with a uniform minimum Rust version.
    /// Supply the major and minor version. Report activation for each attribute and each conditional payload.
    /// Include all enclosing conditions and the test harness. Exclude expansions and unknown contexts.
    /// Resolve the effective rule level at each returned site. An expectation belongs to the driver.
    ///
    /// # Errors
    /// Return the same syntax, work and directive errors as [`SourcePolicy::read`].
    pub fn check<'a>(
        &self,
        tree: &'a SyntaxTree<'_>,
        work: usize,
        rust: (u16, u16),
        mut active: impl FnMut(Range<usize>) -> bool,
    ) -> Result<(SourcePolicy<'a>, Vec<SourceMatch<'a>>), CheckError<'static>> {
        let mut hits = Hits::default();
        let mut current: Option<SyntaxNode<'a>> = None;
        let mut attributes = Vec::new();
        let policy = SourcePolicy::index(tree, work, |owner, meta| {
            if !meta.conditional && (self.rustfmt || self.feature || self.redundant || self.minimal) {
                configuration::check(self, meta, rust, &mut hits.before);
            }
            if !active(meta.range()) {
                return false;
            }
            if self.not_test && meta.name == b"cfg" && configuration::excludes_tests(meta) {
                let mut hit = SourceMatch::new(NOT_TEST, meta.range(), "code is excluded from test builds")
                    .advice("consider not excluding any code from test builds");
                hit.note = Some("this could increase code coverage despite not actually being tested");
                hits.early.push(hit);
            }
            if self.needs_owner(meta) {
                // A function's inner attributes belong to its body in the tree and to the function in Clippy.
                if meta.inner
                    && owner.kind() == NodeKind::Block
                    && let Some(item) = current
                    && item.kind() == NodeKind::Item
                    && item
                        .child_nodes()
                        .any(|n| n.kind() == NodeKind::Block && n.range() == owner.range())
                {
                    attributes.push(meta);
                    return true;
                }
                if let Some(previous) = current
                    && previous.range() != owner.range()
                {
                    items::check(self, previous, &attributes, rust, &mut hits);
                    attributes.clear();
                }
                current = Some(owner);
                attributes.push(meta);
            }
            true
        })?;
        if let Some(owner) = current {
            items::check(self, owner, &attributes, rust, &mut hits);
        }
        if rust >= (1, 81) && (self.allow || self.reason) {
            for (site, m) in policy.marker_sites() {
                if !(if m.rule == ALLOW { self.allow } else { self.reason }) {
                    continue;
                }
                let change = m.suggestion();
                let mut hit = SourceMatch::new(m.rule, m.range, m.message);
                hit.site = site;
                if let Some((_, text)) = change {
                    hit = hit.advice("replace it with");
                    hit.change = Change::Replace(text);
                } else {
                    hit = hit.advice("try adding a reason at the end with `, reason = \"..\"`");
                }
                hits.early.push(hit);
            }
            // A name replacement and a missing reason can start on the same attribute.
            hits.early.sort_by_key(|m| m.site);
        }
        hits.before.append(&mut hits.early);
        hits.before.append(&mut hits.late);
        Ok((policy, hits.before))
    }

    fn needs_owner(&self, meta: Meta<'_>) -> bool {
        self.mixed
            || match meta.name {
                b"allow" | b"expect" | b"warn" | b"deny" | b"forbid" => {
                    self.restriction || self.duplicate || self.import
                }
                b"deprecated" => self.note || self.since || self.version,
                b"ignore" => self.ignore,
                b"should_panic" => self.panic,
                b"repr" => self.packed,
                b"inline" => self.inline,
                _ => false,
            }
    }
}

#[derive(Default)]
struct Hits<'a> {
    before: Vec<SourceMatch<'a>>,
    early: Vec<SourceMatch<'a>>,
    late: Vec<SourceMatch<'a>>,
}

// A derive or an active conditional can replace the attribute before Clippy examines its location.
// Only an empty `any()` proves a conditional inert here. Other conditions need verified expansion ranges.
pub(super) fn keeps_range(node: SyntaxNode<'_>) -> bool {
    use arguments::arguments;
    let Some(attr) = Meta::cast(node, node.source()) else {
        return node.single_token().is_some();
    };
    match attr.name {
        b"derive" => false,
        b"cfg_attr" => attr
            .body
            .and_then(|args| arguments(args).next())
            .is_some_and(|a| a.name == b"any" && a.list.is_some_and(|p| arguments(p).next().is_none())),
        _ => true,
    }
}

fn proposal<'a>(mut hit: SourceMatch<'a>, mode: &'static str, text: impl Into<Cow<'a, str>>) -> SourceMatch<'a> {
    hit.change = Change::Proposal(mode, text.into());
    hit
}
