//! Combine prepared module inputs using only the source links supplied by the host.

use std::{borrow::Cow, collections::BTreeMap, ops::Range, sync::Arc};

use rsc_syntax::{Edition, SyntaxTree};

use super::{
    Attribute, Capture, CheckError, Effect, Evaluation, Event, Finding, Form, Level, Limits, RuleLimit, Rules, Scopes,
    Work,
};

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
        args: crate::attribute::Arguments,
        conditional: bool,
    },
    /// A macro invocation, method call or path call. The name holds its written segments joined by `::`.
    Syntax {
        form: Form,
        name: Range<u32>,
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
        // An edit locates the first action of an item by the start of its owner.
        assert!(self.actions.last().is_none_or(|last| last.at as usize <= at));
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
        let slot = rules.slot(attr.name, attr.conditional);
        if slot.is_none() && !str::from_utf8(attr.name).is_ok_and(crate::definition::identifier) {
            return Ok(());
        }
        let args = attr.arguments(source);
        let mut active = false;
        if let Some(index) = slot {
            let group = &rules.patterns[index];
            // Charge in declaration order, even when the compiled selection is empty.
            if let Some(excess) = group.all.get(*remaining) {
                return Err(rules.rules[excess.rule].limit(RuleLimit::Work, attr.range()));
            }
            *remaining -= group.all.len();
            work.predicates += group.workspace;
            active = group.select(args).next().is_some();
        }
        let name = self.name(attr.name);
        self.push(
            at,
            attr.range(),
            Kind::Attribute {
                name,
                slot: slot.map(|index| u16::try_from(index).expect("bounded rule count")),
                args,
                conditional: attr.conditional,
            },
            active,
        );
        Ok(())
    }

    // Record only the uses that the policy's syntax rules match. Each name is a path, so storing all would cost
    // memory for each name of a workspace. A recheck can drop syntax rules. A new syntax rule needs a new preparation.
    pub(super) fn syntax<'a>(
        &mut self,
        at: usize,
        (form, range): (Form, Range<usize>),
        words: &[&[u8]],
        rules: &Rules<'a>,
        remaining: &mut usize,
    ) -> Result<(), CheckError<'a>> {
        *remaining = remaining
            .checked_sub(words.len())
            .ok_or_else(|| CheckError::Work(range.clone()))?;
        if rules.syntax(form, words).next().is_some() {
            let name = self.name(&words.join(&b"::"[..]));
            self.push(at, range, Kind::Syntax { form, name }, true);
        }
        Ok(())
    }

    fn name(&mut self, bytes: &[u8]) -> Range<u32> {
        let start = self.names.len();
        self.names.extend_from_slice(bytes);
        compact(start..self.names.len())
    }

    // Retain inactive attributes too. A later policy can select them after the source has gone away.
    fn reuse<'a>(
        &mut self,
        previous: &Self,
        item: Range<usize>,
        prior: Range<usize>,
        remaining: &mut usize,
    ) -> Result<(), CheckError<'a>> {
        let shift = |pos: u32| item.start + (pos as usize - prior.start);
        let first = previous
            .actions
            .partition_point(|action| (action.at as usize) < prior.start);
        if previous
            .actions
            .get(first)
            .is_none_or(|action| action.at as usize >= prior.end)
        {
            return Ok(());
        }
        let mut active = previous.active.partition_point(|&i| (i as usize) < first);
        for (index, action) in previous.actions.iter().enumerate().skip(first) {
            if action.at as usize >= prior.end {
                break;
            }
            let enabled = previous.active.get(active) == Some(&offset(index));
            active += usize::from(enabled);
            let cost = match &action.kind {
                Kind::Attribute { name, .. } | Kind::Syntax { name, .. } => 1 + expand(name).len().div_ceil(64),
                _ => 1,
            };
            *remaining = remaining
                .checked_sub(cost)
                .ok_or_else(|| CheckError::Work(item.clone()))?;
            let kind = match &action.kind {
                Kind::Child => Kind::Child,
                Kind::Expect { rule, end, supported } => Kind::Expect {
                    rule: *rule,
                    end: offset(shift(*end)),
                    supported: *supported,
                },
                Kind::Attribute {
                    name,
                    slot,
                    args,
                    conditional,
                } => Kind::Attribute {
                    name: self.name(&previous.names[expand(name)]),
                    slot: *slot,
                    args: *args,
                    conditional: *conditional,
                },
                Kind::Syntax { form, name } => Kind::Syntax {
                    form: *form,
                    name: self.name(&previous.names[expand(name)]),
                },
            };
            self.push(
                shift(action.at),
                shift(action.range.start)..shift(action.range.end),
                kind,
                enabled,
            );
        }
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
    inputs: Arc<Inputs>,
    work: Work,
}

/// A prepared module paired with its exact tree for comparison after an edit.
#[derive(Debug)]
pub struct ModuleRevision<'p, 'a, 't> {
    module: PreparedModule<'p, 'a>,
    tree: &'t SyntaxTree<'t>,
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
    /// The previous selection skipped syntax, or lacked a syntax rule of this policy. Prepare the root with this policy.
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
        self.prepare(tree, work, |evaluation| evaluation.walk(tree.root()))
    }

    /// Keep a borrowed tree with its local facts for [source edits](ModuleRevision::update).
    ///
    /// # Errors
    /// Returns the same errors as [`Self::prepare_module`].
    pub fn module_revision<'p, 't>(
        &'p self,
        tree: &'t SyntaxTree<'_>,
        work: usize,
    ) -> Result<ModuleRevision<'p, 'a, 't>, CheckError<'a>> {
        Ok(ModuleRevision {
            module: self.prepare_module(tree, work)?,
            tree,
        })
    }

    fn prepare<'t>(
        &self,
        tree: &'t SyntaxTree<'_>,
        work: usize,
        walk: impl FnOnce(&mut Evaluation<'_, 'a, 't>) -> Result<(), CheckError<'a>>,
    ) -> Result<PreparedModule<'_, 'a>, CheckError<'a>> {
        let mut inputs = Inputs::default();
        let mut counts = Work::default();
        self.evaluate(
            tree,
            Limits { work, findings: 0 },
            Capture::Module(&mut inputs),
            &mut counts,
            walk,
        )?;
        Ok(PreparedModule {
            policy: self,
            edition: tree.edition(),
            inputs: Arc::new(inputs),
            work: counts,
        })
    }
}

impl<'p, 'a> ModuleRevision<'p, 'a, '_> {
    /// Borrow the local facts for a check with the current child links.
    pub fn prepared(&self) -> &PreparedModule<'p, 'a> {
        &self.module
    }

    /// Release the tree borrow and keep the local facts for linking and policy changes.
    pub fn into_prepared(self) -> PreparedModule<'p, 'a> {
        self.module
    }

    /// Compare items under the original policy. A new edition or grammar entry requires fresh preparation.
    /// Relocate local facts only. The next linked check applies all current enclosing expectations.
    ///
    /// # Errors
    /// Reject incomplete evaluation or exhausted work. The previous revision stays available.
    pub fn update<'t>(
        &self,
        tree: &'t SyntaxTree<'_>,
        mut work: usize,
    ) -> Result<ModuleRevision<'p, 'a, 't>, CheckError<'a>> {
        let policy = self.module.policy;
        if !self.tree.same_grammar(tree) {
            return policy.module_revision(tree, work);
        }
        if policy.changed_imports(self.tree, tree) {
            return policy.module_revision(tree, work);
        }
        let module = if policy.unchanged(self.tree, tree, &mut work)? {
            PreparedModule {
                inputs: Arc::clone(&self.module.inputs),
                work: Work::default(),
                ..self.module
            }
        } else {
            policy.prepare(tree, work, |evaluation| {
                evaluation.walk_edit(tree.root(), self.tree.root(), |eval, item, prior| {
                    let inputs = eval
                        .scopes
                        .capture
                        .module()
                        .expect("a module edit records local inputs");
                    inputs.reuse(&self.module.inputs, item, prior, &mut eval.remaining)
                })
            })?
        };
        Ok(ModuleRevision { module, tree })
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
        // A preparation records only the uses of its own syntax rules.
        if !self.policy.needs_syntax() || !self.policy.covers(policy) {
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
        let mut spend = |rule: Option<usize>| {
            *remaining = remaining.checked_sub(1).ok_or_else(|| match rule {
                Some(index) => policy.rules[index].limit(RuleLimit::Work, range.clone()),
                None => CheckError::Work(range.clone()),
            })?;
            Ok(())
        };
        // The first match pays for the action. Unselected attributes and links have no responsible rule.
        let mut begin = |rule| {
            spend(rule)?;
            scopes.close(at)
        };
        match &action.kind {
            Kind::Expect { rule, end, supported } => {
                let prior = usize::from(*rule);
                let target = if original {
                    Some(prior)
                } else {
                    let name = self.policy.rules[prior]
                        .name
                        .split_once("::")
                        .expect("validated identity");
                    policy.by_name.get(&name).copied()
                };
                begin(target.filter(|&i| policy.rules[i].level != Level::Allow))?;
                let index = target.ok_or_else(|| CheckError::UnknownExpectation(range.clone()))?;
                if !original {
                    match policy.rules[index].level {
                        Level::Allow => return Ok(None),
                        Level::Forbid => return Err(CheckError::ForbiddenExpectation(range)),
                        _ if !supported => return Err(CheckError::ExpectationScope(range)),
                        _ => {}
                    }
                }
                scopes.add(index, at..*end as usize, range)?;
            }
            Kind::Attribute {
                name,
                slot,
                args,
                conditional,
            } => {
                let index = if original {
                    slot.map(usize::from)
                } else {
                    policy.slot(&self.inputs.names[expand(name)], *conditional)
                };
                let mut selected = index
                    .into_iter()
                    .flat_map(|i| policy.patterns[i].select(*args))
                    .peekable();
                begin(selected.peek().map(|p| p.rule))?;
                for (i, pattern) in selected.enumerate() {
                    if i != 0 {
                        spend(Some(pattern.rule))?;
                    }
                    scopes.apply(Event {
                        at,
                        range: range.clone(),
                        effect: Effect::Match(pattern.rule),
                    })?;
                }
            }
            Kind::Syntax { form, name } => {
                let words: Vec<&[u8]> = self.inputs.names[expand(name)]
                    .split(|&b| b == b':')
                    .filter(|word| !word.is_empty())
                    .collect();
                let mut selected = policy.syntax(*form, &words).peekable();
                begin(selected.peek().copied())?;
                for (i, rule) in selected.enumerate() {
                    if i != 0 {
                        spend(Some(rule))?;
                    }
                    scopes.apply(Event {
                        at,
                        range: range.clone(),
                        effect: Effect::Match(rule),
                    })?;
                }
            }
            Kind::Child => {
                begin(None)?;
                return Ok(Some(range));
            }
        }
        Ok(None)
    }
}
