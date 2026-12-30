//! Reuse a completed file after a source edit or a policy change. The caller owns each tree and decides how long to retain the result.

use std::{ops::Range, sync::Arc};

use rsc_syntax::{NodeKind, SyntaxNode, SyntaxTree};

use crate::{
    CheckError, Finding, Level, Limits, Rule, Rules,
    check::{Capture, Evaluation, Event, imports::Imports, opaque},
};

/// Work performed by this request. Reading an existing result performs no lint work.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Work {
    /// Item nodes entered by the evaluator, including nested items.
    pub visited_items: usize,
    /// Enabled workspace predicates dispatched on a matching attribute, and syntax rule matches.
    pub predicates: usize,
    /// Item subtrees reused as a unit, including those inside changed items.
    pub reused_items: usize,
}

/// The selected policy or its findings disagree with a rule author's example.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExampleError<'a> {
    /// The example names a rule outside the selected registry.
    UnknownRule(&'a str),
    /// A disabled rule cannot validate even a negative example.
    Disabled(&'a Rule<'a>),
    /// The first difference in source order. A missing side means the other side has an extra entry.
    Mismatch {
        /// The rule under test, including its definition location.
        rule: &'a Rule<'a>,
        /// The next byte range from the author.
        expected: Option<Range<usize>>,
        /// The next finding or an unfulfilled expectation for this rule.
        actual: Option<&'a Finding<'a>>,
    },
}

#[derive(Debug)]
struct Completed<'a> {
    findings: Vec<Finding<'a>>,
    events: Vec<Event>,
}

/// Immutable findings for one tree and one compiled policy. Readers can borrow them concurrently.
#[derive(Debug)]
pub struct CheckedFile<'policy, 'rules, 'tree> {
    rules: &'policy Rules<'rules>,
    tree: &'tree SyntaxTree<'tree>,
    completed: Arc<Completed<'rules>>,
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
        self.revise(tree, limits, |evaluation| evaluation.walk(tree.root()))
    }

    /// Apply this policy to the original tree of a completed check.
    ///
    /// Reuse the recorded events when only levels or messages change and the enabled patterns stay the same.
    /// A changed selection with syntax rules checks the tree again. Attribute rules alone can reuse individual matches.
    ///
    /// # Errors
    /// Returns the same errors as [`Rules::check_file`]. The earlier result stays valid.
    pub fn recheck<'p, 't>(
        &'p self,
        previous: &CheckedFile<'_, '_, 't>,
        limits: Limits,
    ) -> Result<CheckedFile<'p, 'rules, 't>, CheckError<'rules>> {
        if !previous.rules.needs_syntax() || !self.needs_syntax() {
            return self.check_file(previous.tree, limits);
        }
        self.revise(previous.tree, limits, |evaluation| {
            evaluation.recheck(previous.tree.root(), previous.rules, &previous.completed.events)
        })
    }

    fn revise<'p, 't>(
        &'p self,
        tree: &'t SyntaxTree<'_>,
        limits: Limits,
        walk: impl FnOnce(&mut Evaluation<'_, 'rules, 't>) -> Result<(), CheckError<'rules>>,
    ) -> Result<CheckedFile<'p, 'rules, 't>, CheckError<'rules>> {
        let mut work = Work::default();
        let mut events = Vec::new();
        let findings = self.evaluate(tree, limits, Capture::File(&mut events), &mut work, walk)?;
        Ok(CheckedFile {
            rules: self,
            tree,
            completed: Arc::new(Completed { findings, events }),
            work,
        })
    }
}

impl<'p, 'rules> CheckedFile<'p, 'rules, '_> {
    /// Borrow all findings in source order.
    pub fn findings(&self) -> &[Finding<'rules>] {
        &self.completed.findings
    }

    /// Return the work of the request that produced this result.
    pub fn work(&self) -> Work {
        self.work
    }

    /// Compare one enabled rule with the author's exact byte ranges in source order.
    /// Supply an empty slice for a negative example. Other rules can share the same checked file.
    ///
    /// # Errors
    /// Reject unknown or disabled rules. Report the first missing, unexpected, or misplaced finding.
    /// A reported unfulfilled expectation for this rule also fails its example.
    pub fn verify_example<'a>(&'a self, name: &'a str, expected: &[Range<usize>]) -> Result<(), ExampleError<'a>> {
        let index = name
            .split_once("::")
            .and_then(|key| self.rules.by_name.get(&key))
            .ok_or(ExampleError::UnknownRule(name))?;
        let rule = &self.rules.rules[*index];
        if rule.level == Level::Allow {
            return Err(ExampleError::Disabled(rule));
        }
        let mut ranges = expected.iter();
        for finding in self.findings() {
            let own = finding.rule == name;
            if !own && finding.expected_rule != Some(name) {
                continue;
            }
            let next = ranges.next();
            if !own || next != Some(&finding.range) {
                return Err(ExampleError::Mismatch {
                    rule,
                    expected: next.cloned(),
                    actual: Some(finding),
                });
            }
        }
        if let Some(range) = ranges.next() {
            return Err(ExampleError::Mismatch {
                rule,
                expected: Some(range.clone()),
                actual: None,
            });
        }
        Ok(())
    }

    /// Check a new tree under this result's policy. An unchanged tree shares the original findings.
    /// Across an edit, equal items can reuse findings at their new byte offsets.
    /// A change of edition or grammar entry requires a clean evaluation.
    ///
    /// # Errors
    /// Returns a typed error for an incomplete evaluation. The previous result remains usable.
    pub fn update<'t>(
        &self,
        tree: &'t SyntaxTree<'_>,
        mut limits: Limits,
    ) -> Result<CheckedFile<'p, 'rules, 't>, CheckError<'rules>> {
        let root = tree.root();
        if !self.tree.same_grammar(tree) {
            return self.rules.check_file(tree, limits);
        }
        if self.rules.unchanged(self.tree, tree, &mut limits.work)? {
            if self.findings().len() > limits.findings {
                return Err(Event::first_excess(&self.completed.events, limits.findings, self.rules));
            }
            return Ok(CheckedFile {
                rules: self.rules,
                tree,
                completed: Arc::clone(&self.completed),
                work: Work::default(),
            });
        }
        self.rules.revise(tree, limits, |evaluation| {
            evaluation.walk_edit(root, self.tree.root(), |eval, item, prior| {
                eval.reuse_events(item, prior, &self.completed.events)
            })
        })
    }
}

impl<'a> Rules<'a> {
    // The caller checks the grammar before comparing source bytes.
    pub(super) fn unchanged(
        &self,
        previous: &SyntaxTree<'_>,
        tree: &SyntaxTree<'_>,
        remaining: &mut usize,
    ) -> Result<bool, CheckError<'a>> {
        if !self.needs_syntax() || std::ptr::eq(previous, tree) {
            return Ok(true);
        }
        same(previous.source(), tree.source(), remaining, tree.root().range())
    }
}

impl<'a, 't> Evaluation<'_, 'a, 't> {
    // Visit owners in source order. Each changed parent aligns its children from both ends.
    // Equal item bytes are the proof for reuse. Positions only select candidates.
    pub(super) fn walk_edit(
        &mut self,
        root: SyntaxNode<'t>,
        previous: SyntaxNode<'_>,
        reuse: impl Fn(&mut Self, Range<usize>, Range<usize>) -> Result<(), CheckError<'a>>,
    ) -> Result<(), CheckError<'a>> {
        let follows = self.imports.enabled;
        let mut pending = vec![(root, Step::Check(Some(previous)))];
        let mut old = Vec::new();
        while let Some((owner, step)) = pending.pop() {
            let parent = match step {
                Step::Reuse(range) => {
                    self.reuse_item(owner)?;
                    reuse(self, owner.range(), range)?;
                    continue;
                }
                Step::Check(None) => {
                    self.walk(owner)?;
                    continue;
                }
                // A block item can change a binding inside an unchanged nested function.
                // A macro call walks its group after its path.
                Step::Check(Some(_)) if follows && owner.kind() == NodeKind::Block || self.reads_groups(owner) => {
                    self.walk(owner)?;
                    continue;
                }
                Step::Check(Some(parent)) => parent,
            };
            self.visit(owner)?;
            let changed = self.imports.changed(owner, parent);
            let base = pending.len();
            for child in owner.child_nodes().filter(|node| !opaque(node.kind())) {
                pending.push((child, Step::Check(None)));
            }
            let children = &mut pending[base..];
            if children.is_empty() {
                continue;
            }
            old.clear();
            for node in parent.child_nodes() {
                spend(&mut self.remaining, 1, owner.range())?;
                if !opaque(node.kind()) {
                    old.push(node);
                }
            }
            let total = children.len();
            for (i, (child, step)) in children.iter_mut().enumerate() {
                if !changed || Imports::independent(*child, owner, parent) {
                    *step = align(*child, &old, i, total, &mut self.remaining)?;
                }
            }
            children.reverse();
        }
        Ok(())
    }
}

enum Step<'a> {
    Check(Option<SyntaxNode<'a>>),
    Reuse(Range<usize>),
}

fn align<'a, 't>(
    child: SyntaxNode<'_>,
    old: &[SyntaxNode<'t>],
    index: usize,
    total: usize,
    remaining: &mut usize,
) -> Result<Step<'t>, CheckError<'a>> {
    let from_end = old.len().checked_sub(total - index).filter(|&j| j != index);
    let mut parent = None;
    for j in std::iter::once(index).chain(from_end) {
        let Some(&prior) = old.get(j).filter(|p| p.kind() == child.kind()) else {
            continue;
        };
        if child.kind() == NodeKind::Item && same(prior.text(), child.text(), remaining, child.range())? {
            return Ok(Step::Reuse(prior.range()));
        }
        parent.get_or_insert(prior);
    }
    Ok(Step::Check(parent))
}

fn spend<'a>(remaining: &mut usize, units: usize, at: Range<usize>) -> Result<(), CheckError<'a>> {
    *remaining = remaining.checked_sub(units).ok_or(CheckError::Work(at))?;
    Ok(())
}

fn same<'a>(left: &[u8], right: &[u8], remaining: &mut usize, at: Range<usize>) -> Result<bool, CheckError<'a>> {
    if left.len() != right.len() {
        return Ok(false);
    }
    if std::ptr::eq(left, right) {
        return Ok(true);
    }
    spend(remaining, right.len().div_ceil(64), at)?;
    Ok(left == right)
}
