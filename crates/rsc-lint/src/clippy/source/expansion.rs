//! Compare a complete item at verified occurrences. The host owns the expansion path and policy of each occurrence.
//! Never infer expansion, activation or edit permission from the bytes of a macro.

use super::{Change, NumericOptions, Passes, SourceChecks, SourceMatch};
use crate::Level;
use rsc_syntax::{NodeKind, SyntaxTree, parse};
use std::{collections::BTreeSet, ops::Range};

/// One occurrence in compiler order. Nested calls can forward an item without changing its syntax context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemOrigin<'a> {
    /// The item retains caller context. Supply the effective directory for child modules.
    Caller(&'a str),
    /// A local macro supplies the entire item in one expansion context.
    LocalExpansion,
    /// The host cannot prove a complete and uniform mapping for this occurrence.
    Unverified,
}

/// A missing fact stops the entire item comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemError {
    /// The range does not select exactly one complete item at physical token boundaries.
    InvalidItem(Range<usize>),
    /// The host lacks a verified mapping for this occurrence index.
    Origin(usize),
    /// The host could not decide a selected rule at this occurrence and physical position.
    Policy {
        /// Index in the supplied occurrences.
        occurrence: usize,
        /// Canonical selector.
        rule: &'static str,
        /// Policy site in the original file.
        site: usize,
    },
    /// The comparison exceeded the node budget for this item.
    Work,
}

/// One diagnostic at its first matching occurrence. Proposals are for comparison only.
#[derive(Debug)]
pub struct ItemMatch<'a> {
    /// Host identity for this file revision.
    pub file: usize,
    /// Index in the supplied occurrences.
    pub occurrence: usize,
    /// Effective level at the policy site.
    pub level: Level,
    /// All ranges use the original file's byte positions.
    pub finding: SourceMatch<'a>,
}

/// One compiler-validated free item. Parse its original bytes once across all selectors and occurrences.
#[derive(Debug)]
pub struct SourceItem<'s> {
    file: usize,
    start: usize,
    tree: SyntaxTree<'s>,
    numbers: NumericOptions,
    allow_one_hash: bool,
}

impl<'s> SourceItem<'s> {
    /// Read a contiguous item from the original file, including any outer attributes in the selected syntax.
    /// The host verifies the file revision and the compiler's complete item range first.
    ///
    /// # Errors
    /// Reject invalid ranges, partial tokens, multiple items and syntax errors.
    pub fn parse(file: usize, source: &SyntaxTree<'s>, range: Range<usize>) -> Result<Self, ItemError> {
        let invalid = || ItemError::InvalidItem(range.clone());
        let bytes = source.source().get(range.clone()).ok_or_else(invalid)?;
        let tree = parse(bytes, source.edition());
        let item = {
            let mut nodes = tree.root().child_nodes();
            let item = nodes.next().ok_or_else(invalid)?;
            if nodes.next().is_some() {
                return Err(invalid());
            }
            item
        };
        if item.kind() != NodeKind::Item || item.range() != (0..bytes.len()) || !tree.diagnostics().is_empty() {
            return Err(invalid());
        }
        let mut tokens = item.tokens();
        let first = tokens.next().ok_or_else(invalid)?;
        let last = tokens.last().ok_or_else(invalid)?;
        for (kind, local) in [first, last] {
            if source.token_kind(&(range.start + local.start..range.start + local.end)) != Some(kind) {
                return Err(invalid());
            }
        }
        Ok(Self {
            file,
            start: range.start,
            tree,
            numbers: NumericOptions::default(),
            allow_one_hash: false,
        })
    }

    /// Apply the invoking package's literal settings. A new item uses the pinned defaults.
    #[must_use]
    pub fn with_literals(mut self, numbers: NumericOptions, allow_one_hash: bool) -> Self {
        self.numbers = numbers;
        self.allow_one_hash = allow_one_hash;
        self
    }

    /// Read local directives once with [`crate::clippy::SourcePolicy::read`]. Its positions start at the item.
    pub fn tree(&self) -> &SyntaxTree<'s> {
        &self.tree
    }

    /// Compare item-local selectors. Supply every active occurrence, including repeated substitutions.
    /// Single-component imports need the enclosing module and its siblings. Compare those only on a complete file.
    /// An empty list means that the compiler discarded the input. Exclude mixed contexts and partially active items.
    /// Resolve the effective level for each occurrence, selector and item-relative policy site.
    /// Include competing raw string and rest pattern levels even for a single selected rule.
    /// Verify the minimum Rust version. For `option_env_unwrap`, return `Allow` for a shadow and `None` for unknown identity.
    /// The host retains all expectation decisions. Return `Allow` for a suppressed finding.
    ///
    /// # Errors
    /// Reject uncertain origins, missing levels and exhausted work without returning partial findings.
    pub fn check<'a>(
        &'a self,
        origins: &[ItemOrigin<'_>],
        mut work: usize,
        include: impl Fn(&'static str) -> bool,
        mut level: impl FnMut(usize, &'static str, usize) -> Option<Level>,
    ) -> Result<Vec<ItemMatch<'a>>, ItemError> {
        let mut hits = Vec::new();
        let mut pending = Vec::new();
        let mut seen = BTreeSet::new();
        for (occurrence, &origin) in origins.iter().enumerate() {
            let directory = match origin {
                ItemOrigin::Caller(path) => path,
                ItemOrigin::LocalExpansion => "",
                ItemOrigin::Unverified => return Err(ItemError::Origin(occurrence)),
            };
            let expanded = origin == ItemOrigin::LocalExpansion;
            let selected = |name| {
                // A forwarded doc comment has already become a doc attribute.
                let active = if expanded {
                    in_expansion(name)
                } else {
                    name != super::tokens::TABS
                };
                active && name != super::SINGLE_COMPONENT_PATH_IMPORTS && include(name)
            };
            let mut run = Passes::new(selected);
            // The early pass checks a generated tail. The later return check excludes generated signatures.
            run.unit_returns &= !expanded;
            if run == Passes::default() {
                continue;
            }
            run.expanded = expanded;
            run.forwarded = !expanded;
            let mut checks = SourceChecks::with_passes(run, self.numbers, self.allow_one_hash, directory);
            let mut resolve = |rule, site| {
                level(occurrence, rule, site).ok_or(ItemError::Policy {
                    occurrence,
                    rule,
                    site: self.start + site,
                })
            };
            for node in self.tree.root().descendants() {
                work = work.checked_sub(1).ok_or(ItemError::Work)?;
                // Hold only this node's candidates until the competing policy is known.
                let mut competing = Ok(None);
                checks.visit(
                    node,
                    |rule, site| {
                        competing = resolve(rule, site).map(|l| Some((rule, site, l)));
                        !matches!(competing, Ok(Some((_, _, Level::Allow))))
                    },
                    |hit| {
                        if selected(hit.rule) {
                            pending.push(hit)
                        }
                    },
                );
                let known = competing?;
                for mut hit in pending.drain(..) {
                    let rule = hit.rule;
                    let level = match known {
                        Some((name, site, l)) if name == rule && site == hit.site => l,
                        _ => resolve(rule, hit.site)?,
                    };
                    if level == Level::Allow {
                        continue;
                    }
                    // A different parent directory changes the module advice even at the same source range.
                    let path = if rule == "clippy::inline_modules" {
                        directory.trim_end_matches(std::path::is_separator)
                    } else {
                        ""
                    };
                    if origins.len() > 1
                        && !seen.insert((
                            rule,
                            hit.range.start,
                            hit.range.end,
                            hit.related.as_ref().map(|(r, _)| (r.start, r.end)),
                            level as u8,
                            path,
                            expanded,
                            hit.message.clone(),
                        ))
                    {
                        continue;
                    }
                    hit.relocate(self.start, expanded);
                    hits.push(ItemMatch {
                        file: self.file,
                        occurrence,
                        level,
                        finding: hit,
                    });
                }
            }
        }
        // Preserve occurrence order within each pass, including repeated substitutions.
        hits.sort_by_key(|hit| hit.finding.late);
        Ok(hits)
    }
}

fn in_expansion(rule: &str) -> bool {
    !matches!(
        rule,
        super::items::BINDINGS
            | super::items::RECEIVER
            | super::items::DOC_GAP
            | super::items::ATTRIBUTE_GAP
            | super::items::STATIC_REFS
            | super::expressions::GROUPINGS
            | "clippy::precedence"
            | "clippy::precedence_bits"
            | "clippy::inline_modules"
            | "clippy::needless_else"
            | "clippy::possible_missing_else"
            | "clippy::suspicious_assignment_formatting"
            | "clippy::suspicious_else_formatting"
            | "clippy::suspicious_unary_op_formatting"
    )
}

impl SourceMatch<'_> {
    fn relocate(&mut self, start: usize, expanded: bool) {
        self.site += start;
        self.range = start + self.range.start..start + self.range.end;
        match &mut self.change {
            Change::Remove(range) | Change::Suggest(range, _, _) => *range = start + range.start..start + range.end,
            Change::Raw(_, base) | Change::Precedence(_, base) => *base = start,
            Change::Multipart(_, parts) => {
                for (range, _) in parts {
                    *range = start + range.start..start + range.end;
                }
            }
            Change::BlankLines(gaps) => {
                for gap in gaps {
                    *gap = start + gap.start..start + gap.end;
                }
            }
            _ => {}
        }
        if let Some((range, _)) = &mut self.related {
            *range = start + range.start..start + range.end;
        }
        if expanded
            && self.rule == "clippy::double_parens"
            && let Change::Replace(text) = self.change
        {
            self.change = Change::Proposal("MaybeIncorrect", text.into());
        }
    }
}
