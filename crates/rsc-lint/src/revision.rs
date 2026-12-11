//! Reuse a completed file on the same policy. The caller owns each tree and decides how long to retain the result.

use std::{ops::Range, sync::Arc};

use rsc_syntax::{NodeKind, SyntaxNode, SyntaxTree};

use crate::{CheckError, Finding, Limits, RuleLimit, Rules, attribute::Attribute, check::owners};

/// Work performed by this request. Reading an existing result performs no lint work.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Work {
    /// Item nodes entered by the evaluator, including nested items.
    pub visited_items: usize,
    /// Enabled workspace predicates dispatched on a matching attribute.
    pub predicates: usize,
    /// Top-level items whose previous findings were used during an edit.
    pub reused_items: usize,
}

/// Immutable findings for one tree and one compiled policy. Readers can borrow them concurrently.
#[derive(Debug)]
pub struct CheckedFile<'policy, 'rules, 'tree> {
    rules: &'policy Rules<'rules>,
    tree: &'tree SyntaxTree<'tree>,
    findings: Arc<Vec<Finding<'rules>>>,
    work: Work,
}

impl<'rules> Rules<'rules> {
    /// Check a file and retain the result for readers or a later edit.
    ///
    /// # Errors
    /// Returns the same errors as [`Rules::check`]. An error produces no reusable result.
    pub fn check_file<'p, 't>(
        &'p self,
        tree: &'t SyntaxTree<'_>,
        limits: Limits,
    ) -> Result<CheckedFile<'p, 'rules, 't>, CheckError<'rules>> {
        let mut work = Work::default();
        let findings = self.evaluate(tree, limits, owners(tree.root()), Vec::new(), &mut work)?;
        Ok(CheckedFile {
            rules: self,
            tree,
            findings: Arc::new(findings),
            work,
        })
    }
}

impl<'p, 'rules> CheckedFile<'p, 'rules, '_> {
    /// Borrow all findings in source order.
    pub fn findings(&self) -> &[Finding<'rules>] {
        &self.findings
    }

    /// Return the work of the request that produced this result.
    pub fn work(&self) -> Work {
        self.work
    }

    /// Check a new tree under this result's policy. An unchanged tree shares the original findings.
    /// Across an edit, equal top-level items can reuse findings at their new byte offsets.
    /// A change of edition or a file-wide conditional attribute requires a clean evaluation.
    ///
    /// # Errors
    /// Returns a typed error for an incomplete evaluation. The previous result remains usable.
    pub fn update<'t>(
        &self,
        tree: &'t SyntaxTree<'_>,
        mut limits: Limits,
    ) -> Result<CheckedFile<'p, 'rules, 't>, CheckError<'rules>> {
        let mut work = Work::default();
        let root = tree.root();
        if self.tree.edition() != tree.edition() {
            return self.rules.check_file(tree, limits);
        }
        if !self.rules.needs_syntax()
            || std::ptr::eq(self.tree, tree)
            || same(self.tree.source(), tree.source(), &mut limits, root.range())?
        {
            if let Some(row) = self.findings.get(limits.findings) {
                return Err(self.output_limit(row, row.range.clone()));
            }
            return Ok(CheckedFile {
                rules: self.rules,
                tree,
                findings: Arc::clone(&self.findings),
                work,
            });
        }
        let Some(old) = items(self.tree, &mut limits, root.range())? else {
            return self.rules.check_file(tree, limits);
        };
        let Some(mut next) = items(tree, &mut limits, root.range())? else {
            return self.rules.check_file(tree, limits);
        };
        let mut findings = Vec::new();
        let total = next.len();
        let mut changed = 0;
        for i in 0..total {
            let item = next[i];
            // Align from each end. One insertion or deletion shifts the index of every following item.
            let from_end = old.len().checked_sub(total - i).filter(|&j| j != i);
            let mut matched = None;
            for j in std::iter::once(i).chain(from_end) {
                if let Some(prior) = old.get(j)
                    && same(prior.text(), item.text(), &mut limits, item.range())?
                {
                    matched = Some(prior.range());
                    break;
                }
            }
            if let Some(prior) = matched {
                let first = self.findings.partition_point(|f| f.range.start < prior.start);
                for row in self.findings[first..].iter().take_while(|f| f.range.start < prior.end) {
                    let at = item.range().start;
                    let range = at + (row.range.start - prior.start)..at + (row.range.end - prior.start);
                    spend(&mut limits, 1, range.clone())?;
                    if findings.len() == limits.findings {
                        return Err(self.output_limit(row, range));
                    }
                    findings.push(Finding { range, ..row.clone() });
                }
                work.reused_items += 1;
            } else {
                next[changed] = item;
                changed += 1;
            }
        }
        next.truncate(changed);
        let selected = std::iter::once(root).chain(next.into_iter().flat_map(owners));
        let findings = self.rules.evaluate(tree, limits, selected, findings, &mut work)?;
        Ok(CheckedFile {
            rules: self.rules,
            tree,
            findings: Arc::new(findings),
            work,
        })
    }

    fn output_limit(&self, row: &Finding<'rules>, range: Range<usize>) -> CheckError<'rules> {
        let rule = self
            .rules
            .iter()
            .find(|r| r.name == row.rule)
            .expect("completed finding has a rule");
        CheckError::RuleLimit {
            limit: RuleLimit::Findings,
            rule: row.rule,
            origin: rule.origin.clone(),
            range,
        }
    }
}

fn spend<'a>(limits: &mut Limits, units: usize, at: Range<usize>) -> Result<(), CheckError<'a>> {
    limits.work = limits.work.checked_sub(units).ok_or(CheckError::Work(at))?;
    Ok(())
}

fn same<'a>(left: &[u8], right: &[u8], limits: &mut Limits, at: Range<usize>) -> Result<bool, CheckError<'a>> {
    if left.len() != right.len() {
        return Ok(false);
    }
    if std::ptr::eq(left, right) {
        return Ok(true);
    }
    spend(limits, right.len().div_ceil(64), at)?;
    Ok(left == right)
}

fn items<'a, 't>(
    tree: &'t SyntaxTree<'_>,
    limits: &mut Limits,
    at: Range<usize>,
) -> Result<Option<Vec<SyntaxNode<'t>>>, CheckError<'a>> {
    let mut items = Vec::new();
    for node in tree.root().child_nodes() {
        spend(limits, 1, at.clone())?;
        match node.kind() {
            NodeKind::Item => items.push(node),
            NodeKind::Attribute => {
                spend(limits, node.range().len(), at.clone())?;
                if Attribute::cast(node, tree.source()).is_some_and(|a| a.name == b"cfg_attr") {
                    return Ok(None);
                }
            }
            _ => return Ok(None),
        }
    }
    Ok(Some(items))
}
