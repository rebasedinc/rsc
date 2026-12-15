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
        })
    }

    /// Read local directives once with [`crate::clippy::SourcePolicy::read`]. Its positions start at the item.
    pub fn tree(&self) -> &SyntaxTree<'s> {
        &self.tree
    }

    /// Compare item-local selectors. Supply every active occurrence, including repeated substitutions.
    /// Single-component imports need the enclosing module and its siblings. Compare those only on a complete file.
    /// An empty list means that the compiler discarded the input. Exclude mixed contexts and partially active items.
    /// Resolve the effective level for each occurrence, selector and item-relative policy site.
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
        let mut seen = BTreeSet::new();
        for (occurrence, &origin) in origins.iter().enumerate() {
            let directory = match origin {
                ItemOrigin::Caller(path) => path,
                ItemOrigin::LocalExpansion => "",
                ItemOrigin::Unverified => return Err(ItemError::Origin(occurrence)),
            };
            let expanded = origin == ItemOrigin::LocalExpansion;
            let selected = |name| (!expanded || in_expansion(name)) && include(name);
            let run = Passes::items(selected);
            if run == Passes::default() {
                continue;
            }
            let mut checks = SourceChecks::with_passes(run, NumericOptions::default(), false, directory);
            for node in self.tree.root().descendants() {
                work = work.checked_sub(1).ok_or(ItemError::Work)?;
                let mut missing = None;
                checks.visit(
                    node,
                    |_, _| false,
                    |mut hit| {
                        let rule = hit.rule;
                        if !selected(rule) || missing.is_some() {
                            return;
                        }
                        let Some(level) = level(occurrence, rule, hit.site) else {
                            missing = Some(ItemError::Policy {
                                occurrence,
                                rule,
                                site: self.start + hit.site,
                            });
                            return;
                        };
                        if level == Level::Allow {
                            return;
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
                                level as u8,
                                path,
                                expanded,
                                hit.message.clone(),
                            ))
                        {
                            return;
                        }
                        hit.relocate(self.start, expanded);
                        hits.push(ItemMatch {
                            file: self.file,
                            occurrence,
                            level,
                            finding: hit,
                        });
                    },
                );
                if let Some(error) = missing {
                    return Err(error);
                }
            }
        }
        Ok(hits)
    }
}

fn in_expansion(rule: &str) -> bool {
    !matches!(
        rule,
        "clippy::inline_modules"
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
        if let Change::Remove(range) | Change::Review(range, _) = &mut self.change {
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
