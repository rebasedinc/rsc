//! Combine prepared module inputs using only the source links supplied by the host.

use std::{collections::BTreeMap, ops::Range};

use rsc_syntax::{Edition, SyntaxTree};

use super::{Capture, CheckError, Effect, Event, Finding, Limits, Rules, Scopes, Work};

// The caller can reuse these actions with a different parent. Suppression belongs to the current scope.
#[derive(Debug)]
pub(crate) enum Action {
    Expect {
        rule: usize,
        scope: Range<usize>,
        marker: Range<usize>,
    },
    Match {
        rule: usize,
        at: usize,
        range: Range<usize>,
    },
    Child(Range<usize>),
}

/// Local matches and scope boundaries for one source revision. Only a complete traversal yields findings.
#[derive(Debug)]
pub struct PreparedModule<'p, 'a> {
    policy: &'p Rules<'a>,
    edition: Edition,
    actions: Vec<Action>,
    work: Work,
}

/// A module check failed. The declaration range belongs to the parent module.
#[derive(Debug, PartialEq, Eq)]
pub enum ModuleError<'a> {
    /// The evaluator stopped in the named module.
    Check {
        /// The caller's module identity.
        module: usize,
        /// The failure in that module's byte coordinates.
        error: CheckError<'a>,
    },
    /// The host returned a child that cannot belong to this traversal.
    Link {
        /// The caller's identity for the declaring module.
        parent: usize,
        /// The original external module declaration.
        range: Range<usize>,
        /// The reason that the evaluator cannot follow this link.
        problem: LinkProblem,
    },
}

/// A module declaration requires a unique child under the same compilation inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkProblem {
    /// The host has no source for this declaration.
    Missing,
    /// A cycle or two links used one module identity.
    Repeated(usize),
    /// The child uses a different compiled registry.
    Policy,
    /// The child uses a different Rust edition.
    Edition,
}

impl<'a> Rules<'a> {
    /// Evaluate local predicates once on a borrowed tree. The work budget bounds the stored actions.
    /// Keep the prepared module with its source revision. A change to an ancestor needs no new preparation.
    ///
    /// # Errors
    /// Reject invalid syntax, malformed or forbidden directives, and exhausted work budgets.
    /// The module traversal checks for duplicate expectations on one owner.
    pub fn prepare_module(&self, tree: &SyntaxTree<'_>, work: usize) -> Result<PreparedModule<'_, 'a>, CheckError<'a>> {
        let mut module = PreparedModule {
            policy: self,
            edition: tree.edition(),
            actions: Vec::new(),
            work: Work::default(),
        };
        self.evaluate(
            tree,
            Limits { work, findings: 0 },
            Capture::Module(&mut module.actions),
            &mut module.work,
            |evaluation| evaluation.walk(tree.root()),
        )?;
        Ok(module)
    }
}

impl<'a> PreparedModule<'_, 'a> {
    /// Return the work of preparing this source. Combining modules runs no predicates.
    pub fn work(&self) -> Work {
        self.work
    }

    /// Follow each external declaration in source order. The host maps the parent identity and
    /// declaration range to a unique module identity and a prepared child. All modules share one policy.
    /// Return each visited module's findings in its own byte coordinates, sorted as in [`Rules::check`].
    ///
    /// # Errors
    /// Reject incomplete links, invalid scopes, and exhausted traversal or output budgets.
    pub fn check<'m>(
        &'m self,
        root: usize,
        limits: Limits,
        resolve: impl FnMut(usize, Range<usize>) -> Option<(usize, &'m Self)>,
    ) -> Result<BTreeMap<usize, Vec<Finding<'a>>>, ModuleError<'a>> {
        self.traverse(root, limits, resolve)
    }

    fn traverse<'m>(
        &'m self,
        root: usize,
        mut limits: Limits,
        mut resolve: impl FnMut(usize, Range<usize>) -> Option<(usize, &'m Self)>,
    ) -> Result<BTreeMap<usize, Vec<Finding<'a>>>, ModuleError<'a>> {
        let mut results = BTreeMap::from([(root, Vec::new())]);
        if !self.policy.needs_syntax() {
            return Ok(results);
        }
        let mut scopes = Scopes::new(self.policy, limits.findings, Capture::None);
        let mut parents = Vec::new();
        let mut module = root;
        let mut actions = self.actions.iter();
        // Each step spends one work unit or pops a parent saved by a child declaration.
        loop {
            let failure = |error| ModuleError::Check { module, error };
            let Some(action) = actions.next() else {
                scopes.close(usize::MAX).map_err(failure)?;
                results.insert(module, scopes.take_findings());
                let Some(parent) = parents.pop() else {
                    break;
                };
                (module, actions, scopes.base, scopes.findings) = parent;
                continue;
            };
            let (at, range) = match action {
                Action::Expect { scope, marker, .. } => (scope.start, marker),
                Action::Match { at, range, .. } => (*at, range),
                Action::Child(range) => (range.start, range),
            };
            limits.work = limits
                .work
                .checked_sub(1)
                .ok_or_else(|| failure(CheckError::Work(range.clone())))?;
            scopes.close(at).map_err(failure)?;
            match action {
                Action::Expect { rule, scope, marker } => {
                    scopes.add(*rule, scope.clone(), marker.clone()).map_err(failure)?
                }
                Action::Match { rule, .. } => scopes
                    .apply(Event {
                        at,
                        range: range.clone(),
                        effect: Effect::Match(*rule),
                    })
                    .map_err(failure)?,
                Action::Child(_) => {
                    let invalid = |problem| ModuleError::Link {
                        parent: module,
                        range: range.clone(),
                        problem,
                    };
                    let (child, input) = resolve(module, range.clone()).ok_or_else(|| invalid(LinkProblem::Missing))?;
                    if !std::ptr::eq(input.policy, self.policy) {
                        return Err(invalid(LinkProblem::Policy));
                    }
                    if input.edition != self.edition {
                        return Err(invalid(LinkProblem::Edition));
                    }
                    if results.insert(child, Vec::new()).is_some() {
                        return Err(invalid(LinkProblem::Repeated(child)));
                    }
                    parents.push((module, actions, scopes.base, std::mem::take(&mut scopes.findings)));
                    module = child;
                    actions = input.actions.iter();
                    scopes.base = scopes.active.len();
                }
            }
        }
        Ok(results)
    }
}
