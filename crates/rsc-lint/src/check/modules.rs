//! Combine prepared module inputs using only the source links supplied by the host.

use std::{borrow::Cow, collections::BTreeMap, ops::Range};

use rsc_syntax::{Edition, SyntaxTree};

use super::{Attribute, Capture, CheckError, Effect, Event, Finding, Level, Limits, RuleLimit, Rules, Scopes, Work};

// The parser bounds each source below 4 GiB. Names occupy disjoint bytes of that source.
fn offset(n: usize) -> u32 {
    u32::try_from(n).expect("offset within a parsed source")
}

fn compact(range: Range<usize>) -> Range<u32> {
    offset(range.start)..offset(range.end)
}

fn expand(range: &Range<u32>) -> Range<usize> {
    range.start as usize..range.end as usize
}

#[derive(Debug)]
struct Action {
    at: u32,
    range: Range<u32>,
    kind: Kind,
}

#[derive(Debug)]
enum Kind {
    Expect {
        rule: u16,
        end: u32,
        supported: bool,
    },
    Attribute {
        name: Range<u32>,
        slot: Option<u16>,
        reason: bool,
    },
    Child,
}

#[derive(Debug, Default)]
pub(crate) struct Inputs {
    actions: Vec<Action>,
    // The original policy pays only for selected actions. Another policy can select any attribute.
    active: Vec<u32>,
    names: Vec<u8>,
}

impl Inputs {
    fn push(&mut self, at: usize, range: Range<usize>, kind: Kind, enabled: bool) {
        if enabled {
            // Only a directive has two actions. Its spelling takes more than two bytes.
            self.active.push(offset(self.actions.len()));
        }
        self.actions.push(Action {
            at: offset(at),
            range: compact(range),
            kind,
        });
    }

    pub(super) fn expectation(
        &mut self,
        rule: usize,
        scope: Range<usize>,
        marker: Range<usize>,
        supported: bool,
        enabled: bool,
    ) {
        self.push(
            scope.start,
            marker,
            Kind::Expect {
                rule: u16::try_from(rule).expect("bounded rule count"),
                end: offset(scope.end),
                supported,
            },
            enabled,
        );
    }

    pub(super) fn attribute<'a>(
        &mut self,
        at: usize,
        attr: Attribute<'_>,
        source: &[u8],
        rules: &Rules<'a>,
        remaining: &mut usize,
        work: &mut Work,
    ) -> Result<(), CheckError<'a>> {
        let slot = rules.by_attribute.get(attr.name).copied();
        if slot.is_none() && !str::from_utf8(attr.name).is_ok_and(crate::definition::identifier) {
            return Ok(());
        }
        let reason = attr.has_reason(source);
        let mut active = false;
        if let Some(index) = slot {
            let group = &rules.patterns[index];
            // Charge in declaration order, even when the compiled selection is empty.
            if let Some(excess) = group.all.get(*remaining) {
                let rule = &rules.rules[excess.rule];
                return Err(CheckError::RuleLimit {
                    limit: RuleLimit::Work,
                    rule: rule.name,
                    origin: rule.origin.clone(),
                    range: attr.node.range(),
                });
            }
            *remaining -= group.all.len();
            work.predicates += group.all.len();
            active = !group.select(reason).is_empty();
        }
        let start = self.names.len();
        self.names.extend_from_slice(attr.name);
        self.push(
            at,
            attr.node.range(),
            Kind::Attribute {
                name: compact(start..self.names.len()),
                slot: slot.map(|index| u16::try_from(index).expect("bounded rule count")),
                reason,
            },
            active,
        );
        Ok(())
    }

    pub(super) fn child(&mut self, range: Range<usize>) {
        self.push(range.start, range, Kind::Child, true);
    }

    fn iter(&self, original: bool) -> impl Iterator<Item = &Action> {
        let len = if original {
            self.active.len()
        } else {
            self.actions.len()
        };
        (0..len).map(move |i| &self.actions[if original { self.active[i] as usize } else { i }])
    }
}

/// Local attribute facts and scope boundaries for one source revision. The caller owns the source.
#[derive(Debug)]
pub struct PreparedModule<'p, 'a> {
    policy: &'p Rules<'a>,
    edition: Edition,
    inputs: Inputs,
    work: Work,
}

/// Findings in physical source order for each module identity.
pub type ModuleFindings<'a> = BTreeMap<usize, Vec<Finding<'a>>>;

/// A complete check of immutable module revisions and the host's links between them.
#[derive(Debug)]
pub struct CheckedModules<'m, 'p, 'a> {
    root: &'m PreparedModule<'p, 'a>,
    id: usize,
    links: Vec<(usize, &'m PreparedModule<'p, 'a>)>,
    findings: ModuleFindings<'a>,
    count: usize,
}

impl<'a> CheckedModules<'_, '_, 'a> {
    /// Borrow the original report without traversing any module.
    pub fn findings(&self) -> &ModuleFindings<'a> {
        &self.findings
    }

    /// Apply a selection to the same revisions and links. No tree or resolver is needed.
    /// Reusing the original registry borrows the report if the output budget permits it.
    ///
    /// # Errors
    /// Reject an unprepared source, invalid expectations or exhausted budgets. Keep the original report intact.
    pub fn recheck<'r>(
        &self,
        policy: &Rules<'r>,
        limits: Limits,
    ) -> Result<Cow<'_, ModuleFindings<'r>>, ModuleError<'r>>
    where
        'a: 'r,
    {
        if std::ptr::eq(policy, self.root.policy) && self.count <= limits.findings {
            return Ok(Cow::Borrowed(&self.findings));
        }
        // Every policy that needs syntax visits exactly the same child declarations in depth-first order.
        let mut links = self.links.iter().copied();
        self.root
            .traverse(policy, self.id, limits, |_, _| links.next())
            .map(|(rows, _)| Cow::Owned(rows))
    }
}

/// A module check failed. The declaration range belongs to the parent module.
#[derive(Debug, PartialEq, Eq)]
pub enum ModuleError<'a> {
    /// The previous selection skipped syntax. Prepare the root before enabling rules.
    Unprepared(usize),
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
            inputs: Inputs::default(),
            work: Work::default(),
        };
        self.evaluate(
            tree,
            Limits { work, findings: 0 },
            Capture::Module(&mut module.inputs),
            &mut module.work,
            |evaluation| evaluation.walk(tree.root()),
        )?;
        Ok(module)
    }
}

impl<'p, 'a> PreparedModule<'p, 'a> {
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
    ) -> Result<ModuleFindings<'a>, ModuleError<'a>> {
        self.traverse(self.policy, root, limits, resolve).map(|(rows, _)| rows)
    }

    /// Keep the validated links and findings from [`Self::check`] for readers and temporary rules.
    ///
    /// # Errors
    /// Returns the same errors as [`Self::check`]. No partial graph escapes.
    pub fn check_linked<'m>(
        &'m self,
        root: usize,
        limits: Limits,
        mut resolve: impl FnMut(usize, Range<usize>) -> Option<(usize, &'m Self)>,
    ) -> Result<CheckedModules<'m, 'p, 'a>, ModuleError<'a>> {
        let mut links = Vec::new();
        let (findings, count) = self.traverse(self.policy, root, limits, |parent, range| {
            let child = resolve(parent, range)?;
            links.push(child);
            Some(child)
        })?;
        Ok(CheckedModules {
            root: self,
            id: root,
            links,
            findings,
            count,
        })
    }

    fn traverse<'m, 'r>(
        &'m self,
        policy: &Rules<'r>,
        root: usize,
        mut limits: Limits,
        mut resolve: impl FnMut(usize, Range<usize>) -> Option<(usize, &'m Self)>,
    ) -> Result<(ModuleFindings<'r>, usize), ModuleError<'r>> {
        let mut results = BTreeMap::from([(root, Vec::new())]);
        if !policy.needs_syntax() {
            return Ok((results, 0));
        }
        if !self.policy.needs_syntax() {
            return Err(ModuleError::Unprepared(root));
        }
        let original = std::ptr::eq(policy, self.policy);
        let mut scopes = Scopes::new(policy, limits.findings, Capture::None);
        let mut parents = Vec::new();
        let mut module = root;
        let mut current = self;
        let mut actions = current.inputs.iter(original);
        // Each step spends one work unit or pops a parent saved by a child declaration.
        loop {
            let failure = |error| ModuleError::Check { module, error };
            let Some(action) = actions.next() else {
                scopes.close(usize::MAX).map_err(failure)?;
                results.insert(module, scopes.take_findings());
                let Some(parent) = parents.pop() else {
                    break;
                };
                (module, current, actions, scopes.base, scopes.findings) = parent;
                continue;
            };
            let Some(range) = current
                .apply(action, original, &mut scopes, &mut limits.work)
                .map_err(failure)?
            else {
                continue;
            };
            let invalid = |problem| ModuleError::Link {
                parent: module,
                range: range.clone(),
                problem,
            };
            let (child, input) = resolve(module, range.clone()).ok_or_else(|| invalid(LinkProblem::Missing))?;
            // A changed selection can only use immutable links that already passed these checks.
            if original {
                if !std::ptr::eq(input.policy, self.policy) {
                    return Err(invalid(LinkProblem::Policy));
                }
                if input.edition != self.edition {
                    return Err(invalid(LinkProblem::Edition));
                }
                if results.insert(child, Vec::new()).is_some() {
                    return Err(invalid(LinkProblem::Repeated(child)));
                }
            }
            parents.push((
                module,
                current,
                actions,
                scopes.base,
                std::mem::take(&mut scopes.findings),
            ));
            module = child;
            current = input;
            actions = current.inputs.iter(original);
            scopes.base = scopes.active.len();
        }
        Ok((results, limits.findings - scopes.remaining_findings))
    }

    // Apply local effects in source order. Return a declaration when the traversal must enter a child.
    fn apply<'r>(
        &self,
        action: &Action,
        original: bool,
        scopes: &mut Scopes<'_, 'r>,
        remaining: &mut usize,
    ) -> Result<Option<Range<usize>>, CheckError<'r>> {
        let policy = scopes.registry;
        let at = action.at as usize;
        let range = expand(&action.range);
        let mut spend = || {
            *remaining = remaining
                .checked_sub(1)
                .ok_or_else(|| CheckError::Work(range.clone()))?;
            Ok(())
        };
        spend()?;
        scopes.close(at)?;
        match &action.kind {
            Kind::Expect { rule, end, supported } => {
                let mut index = usize::from(*rule);
                if !original {
                    let name = self.policy.rules[index]
                        .name
                        .split_once("::")
                        .expect("validated identity");
                    index = *policy
                        .by_name
                        .get(&name)
                        .ok_or_else(|| CheckError::UnknownExpectation(range.clone()))?;
                    match policy.rules[index].level {
                        Level::Allow => return Ok(None),
                        Level::Forbid => return Err(CheckError::ForbiddenExpectation(range)),
                        _ if !supported => return Err(CheckError::ExpectationScope(range)),
                        _ => {}
                    }
                }
                scopes.add(index, at..*end as usize, range)?;
            }
            Kind::Attribute { name, slot, reason } => {
                let index = if original {
                    slot.map(usize::from)
                } else {
                    policy.by_attribute.get(&self.inputs.names[expand(name)]).copied()
                };
                if let Some(index) = index {
                    for (i, pattern) in policy.patterns[index].select(*reason).iter().enumerate() {
                        if i != 0 {
                            spend()?;
                        }
                        scopes.apply(Event {
                            at,
                            range: range.clone(),
                            effect: Effect::Match(pattern.rule),
                        })?;
                    }
                }
            }
            Kind::Child => return Ok(Some(range)),
        }
        Ok(None)
    }
}
