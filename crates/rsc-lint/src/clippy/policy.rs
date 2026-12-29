//! Index authored Clippy levels for one source revision. The host owns configuration and group membership.

use std::{collections::BTreeMap, ops::Range};

use rsc_syntax::{NodeKind, SyntaxTree, list_member};

use crate::{
    CheckError, Level,
    attribute::{Attribute, LintTarget},
    check::{blocking_error, leading_end, opaque, supports_expectation},
};

/// The effective action at a candidate site. Stock Clippy still owns expectation fulfillment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Decision {
    /// Use this level for the comparison.
    Level(Level),
    /// The expectation at this physical range owns the match.
    Expect(Range<usize>),
}

/// A compiler setting that changes the rule level after source directives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LevelLimit {
    /// The project raises or suppresses warnings, including warnings that the source enabled.
    Warnings,
    /// The compiler cap lowers a level.
    Cap,
}

/// A package decision and the source selector that supplied it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrateLevel {
    /// Action after the project settings and inner attributes.
    pub decision: Decision,
    /// Byte range of the rule or group before limits. A project setting has no source range.
    pub selector: Option<Range<usize>>,
    /// The project setting that controls the result after the source selector.
    pub limit: Option<LevelLimit>,
}

/// The two independent settings that cross a module boundary for one rule.
/// The host supplies the module identities used by the linked file check.
#[derive(Clone, Debug)]
pub struct RulePolicy<'a> {
    rule: &'a str,
    groups: &'a [&'a str],
    silent: bool,
    cap: Level,
    force_warn: bool,
    project_group: bool,
    direct: (Option<usize>, Decision),
    warnings: (Option<usize>, Decision),
}

impl<'a> RulePolicy<'a> {
    /// Start with the driver's rule level and its separate `warnings` level. The latter defaults to warn.
    pub fn new(rule: &'a str, groups: &'a [&'a str], level: Level, warnings: Level) -> Self {
        Self {
            rule,
            groups,
            silent: warnings == Level::Allow,
            cap: Level::Forbid,
            force_warn: false,
            project_group: false,
            direct: (None, Decision::Level(level)),
            warnings: (None, Decision::Level(warnings)),
        }
    }

    /// Keep the winning selector. Rust permits a source override of a forbidden group and diagnoses it separately.
    #[must_use]
    pub fn with_project_selector(mut self, selector: Option<&str>) -> Self {
        self.project_group = selector.is_some_and(|name| self.groups.contains(&name));
        self
    }

    /// Apply the driver's final limits to this rule. Use `Forbid` for an absent `--cap-lints`.
    /// Set `force_warn` when `--force-warn` names the rule or a group that contains it.
    /// A forced warning survives both the cap and source expectations. Clippy still checks fulfillment.
    #[must_use]
    pub fn with_limits(mut self, cap: Level, force_warn: bool) -> Self {
        self.cap = cap;
        self.force_warn = force_warn;
        self
    }

    /// Select a declaration or candidate in this module. Reuse the result for each site in a child file.
    /// Return `None` for a position outside the file.
    pub fn at(&self, source: &SourcePolicy<'_>, module: usize, at: usize) -> Option<Self> {
        (at < source.len).then(|| self.clone().select(source, module, Some(at)))
    }

    /// Resolve a package check at the crate root. Ignore attributes on the first item.
    pub fn crate_level(&self, source: &SourcePolicy<'_>, module: usize) -> (Option<usize>, Decision) {
        self.clone().select(source, module, None).decision()
    }

    fn targets(&self) -> impl Iterator<Item = LintTarget<'a>> + use<'a> {
        // `clippy::all` is the pinned name of the default group, as in `#[allow(unused_unsafe, clippy::all)]`.
        let all = self.groups.contains(&"clippy::default").then_some("clippy::all");
        std::iter::once(self.rule)
            .chain(self.groups.iter().copied())
            .chain(all)
            .map(LintTarget::named)
    }

    fn direct_scope<'s>(&self, source: &'s SourcePolicy<'_>, at: Option<usize>) -> Option<&'s Scope>
    where
        'a: 's,
    {
        self.targets()
            .filter_map(|target| source.scope(at, target))
            .max_by_key(|entry| entry.marker.start)
    }

    fn via_warnings(&self) -> bool {
        self.direct.1 == Decision::Level(Level::Warn) && self.warnings.1 != Decision::Level(Level::Warn)
    }

    /// Before expansion a loaded file sees only the attributes attached to its own `mod` item.
    pub(super) fn declaration(self, source: &SourcePolicy<'_>, module: usize, at: usize) -> Self {
        self.select_where(source, module, Some(at), |s| !s.file && s.owner.start == at)
    }

    fn select(self, source: &SourcePolicy<'_>, module: usize, at: Option<usize>) -> Self {
        self.select_where(source, module, at, |_| true)
    }

    fn select_where(
        mut self,
        source: &SourcePolicy<'_>,
        module: usize,
        at: Option<usize>,
        include: impl Fn(&Scope) -> bool,
    ) -> Self {
        if let Some(entry) = self.direct_scope(source, at).filter(|s| include(s)) {
            self.direct = (Some(module), entry.action.clone());
        }
        if (at.is_some() || self.direct.1 == Decision::Level(Level::Warn))
            && let Some(group) = source.scope(at, LintTarget::Warnings)
            && include(group)
        {
            self.warnings = (Some(module), group.action.clone());
        }
        self
    }

    /// Return the module that holds the directive and its decision. A project setting has no module.
    /// An expectation range belongs to that module, even when another file contains the candidate.
    pub fn decision(self) -> (Option<usize>, Decision) {
        let (module, decision, _) = self.resolve();
        (module, decision)
    }

    // Select the origin with the level. A final allowance alone cannot distinguish a cap from -A warnings.
    fn resolve(&self) -> (Option<usize>, Decision, Option<LevelLimit>) {
        use Level::{Allow, Deny, Forbid, Warn};

        if self.force_warn {
            return (None, Decision::Level(Warn), None);
        }
        let group = self.via_warnings();
        let (site, requested) = if group { &self.warnings } else { &self.direct };
        if let Decision::Level(level) = requested {
            let limited = match (*level, self.cap) {
                (Allow, _) => None,
                (_, Allow) => Some((Allow, LevelLimit::Cap)),
                // A cap can turn a source denial into a warning that `-A warnings` disables.
                (Warn, _) | (_, Warn) if self.silent => Some((Allow, LevelLimit::Warnings)),
                (Deny | Forbid, Warn) => Some((Warn, LevelLimit::Cap)),
                (Forbid, Deny) => Some((Deny, LevelLimit::Cap)),
                _ => None,
            };
            if let Some((level, limit)) = limited {
                return (None, Decision::Level(level), Some(limit));
            }
        }
        let limit = (group && site.is_none()).then_some(LevelLimit::Warnings);
        (*site, requested.clone(), limit)
    }
}

/// Crate directives for one root and one set of host configuration facts.
/// Read them once for all selected package rules. Keep uncertain targets until the rule is known.
#[derive(Debug)]
pub struct CratePolicy<'a> {
    changes: Vec<CrateDirective<'a>>,
}

#[derive(Debug)]
struct CrateDirective<'a> {
    target: LintTarget<'a>,
    action: Decision,
    selector: Range<usize>,
    uncertain: bool,
}

impl<'a> CratePolicy<'a> {
    /// Ask the host for each predicate without the outer parentheses. An unknown answer must be `None`.
    /// Keep the directives before a false crate condition. A later directive can still need a target fact.
    /// Return `None` for a payload that could introduce unknown directives.
    ///
    /// # Errors
    /// Returns a blocking syntax error or a work limit.
    pub fn read(
        tree: &'a SyntaxTree<'_>,
        work: usize,
        mut active: impl FnMut(&[u8]) -> Option<bool>,
    ) -> Result<Option<Self>, CheckError<'static>> {
        let source = tree.source();
        let mut remaining = work
            .checked_sub(tree.diagnostics().len())
            .ok_or(CheckError::Work(0..source.len()))?;
        if let Some(error) = blocking_error(tree) {
            return Err(CheckError::Syntax(error.clone()));
        }
        let mut changes = Vec::new();
        let mut reachable = Some(true);
        for node in tree.root().child_nodes() {
            if reachable == Some(false) {
                break;
            }
            remaining = remaining.checked_sub(1).ok_or_else(|| CheckError::Work(node.range()))?;
            if node.kind() != NodeKind::Attribute {
                continue;
            }
            remaining = remaining
                .checked_sub(node.range().len())
                .ok_or_else(|| CheckError::Work(node.range()))?;
            let Some(attr) = Attribute::cast(node, source).filter(|a| a.inner) else {
                continue;
            };
            if !attr.crate_payloads(source, Some(true), &mut reachable, &mut active, &mut |item, enabled| {
                let Some(action) = directive(item) else {
                    return !item.conditional;
                };
                let args = item.lint_arguments(source, |target, selector| {
                    changes.push(CrateDirective {
                        target,
                        action: action.clone(),
                        selector,
                        uncertain: enabled.is_none(),
                    });
                });
                !args.unsupported
            }) {
                return Ok(None);
            }
        }
        Ok(Some(Self { changes }))
    }

    /// A conditional selector can block its own rule without blocking an unrelated package rule.
    /// Keep the original byte range through a cap. A forbidden override cannot supply a level.
    #[must_use]
    pub fn level(&self, rule: &RulePolicy<'_>) -> Option<CrateLevel> {
        // No source level, conditional or otherwise, can change a forced warning.
        if rule.force_warn {
            return Some(CrateLevel {
                decision: Decision::Level(Level::Warn),
                selector: None,
                limit: None,
            });
        }
        let mut selected = rule.clone();
        // An inherited module index is not an index into the directives of this root.
        selected.direct.0 = None;
        selected.warnings.0 = None;
        let mut forbidden = !rule.project_group && rule.direct.1 == Decision::Level(Level::Forbid);
        let mut unknown_direct = false;
        let mut unknown_warnings = None;
        // Ordinary levels can lose to a later selector. A prohibition or expectation can still affect the driver.
        let protected = |action: &Decision| matches!(action, Decision::Level(Level::Forbid) | Decision::Expect(_));
        for (i, change) in self.changes.iter().enumerate() {
            if change.target == LintTarget::Warnings {
                if unknown_warnings.is_some_and(protected) {
                    return None;
                }
                unknown_warnings = change.uncertain.then_some(&change.action);
                if !change.uncertain {
                    selected.warnings = (Some(i), change.action.clone());
                } else if protected(&selected.warnings.1) {
                    return None;
                }
            } else if rule.targets().any(|name| name == change.target) {
                // A denial can supply the diagnostic location without lifting an earlier prohibition.
                // A new forbid replaces its origin, even when the level stays the same.
                if forbidden
                    && rule.cap == Level::Forbid
                    && !matches!(change.action, Decision::Level(Level::Deny | Level::Forbid))
                {
                    return None;
                }
                unknown_direct = change.uncertain;
                if !change.uncertain {
                    if change.action == Decision::Level(Level::Forbid) {
                        forbidden = LintTarget::named(rule.rule) == change.target;
                    }
                    selected.direct = (Some(i), change.action.clone());
                } else if protected(&change.action) || protected(&selected.direct.1) {
                    return None;
                }
            } else {
                continue;
            }
            if unknown_direct && protected(&selected.warnings.1)
                || (unknown_direct || selected.direct.1 == Decision::Level(Level::Warn))
                    && unknown_warnings.is_some_and(protected)
            {
                return None;
            }
        }
        // Only the final warning uses the group. Keep uncertainty until the last applicable selector.
        if unknown_direct || unknown_warnings.is_some() && selected.direct.1 == Decision::Level(Level::Warn) {
            return None;
        }
        let index = if selected.via_warnings() {
            // A project group has no source range. Keep the directive that enabled the rule.
            selected.warnings.0.or(selected.direct.0)
        } else if selected.direct.1 == Decision::Level(Level::Warn) && selected.warnings.1 != rule.warnings.1 {
            // A source warn(warnings) can restore a project warning that the group denied.
            selected.direct.0.or(selected.warnings.0)
        } else {
            selected.direct.0
        };
        let resolved = selected.resolve();
        Some(CrateLevel {
            selector: index.map(|i| self.changes[i].selector.clone()),
            decision: resolved.1,
            limit: resolved.2,
        })
    }
}

#[derive(Debug)]
struct Scope {
    owner: Range<usize>,
    file: bool,
    marker: Range<usize>,
    action: Decision,
    outer: Option<usize>,
}

/// Scoped source levels for the candidate rules. Reuse the index across findings on the same revision.
#[derive(Debug)]
pub struct SourcePolicy<'a> {
    levels: BTreeMap<LintTarget<'a>, Vec<Scope>>,
    len: usize,
}

// Owners occur in preorder. Binary search skips earlier siblings. Follow only enclosing scopes after that.
fn enclosing(entries: &[Scope], at: usize) -> Option<usize> {
    let mut index = entries.partition_point(|s| s.owner.start <= at).checked_sub(1)?;
    while entries[index].owner.end <= at {
        index = entries[index].outer?;
    }
    Some(index)
}

fn directive(item: Attribute<'_>) -> Option<Decision> {
    Some(match item.name {
        b"allow" => Decision::Level(Level::Allow),
        b"warn" => Decision::Level(Level::Warn),
        b"deny" => Decision::Level(Level::Deny),
        b"forbid" => Decision::Level(Level::Forbid),
        b"expect" => Decision::Expect(item.range()),
        _ => return None,
    })
}

impl<'a> SourcePolicy<'a> {
    /// Index compiler-validated attributes in a file. Pass the host's activation decision for each conditional payload.
    /// The decision covers all enclosing conditions. An inert native marker must stay inactive.
    ///
    /// # Errors
    /// Returns the blocking syntax error, a work limit or an unsupported directive scope.
    pub fn read(
        tree: &'a SyntaxTree<'_>,
        work: usize,
        mut active: impl FnMut(Range<usize>) -> bool,
    ) -> Result<Self, CheckError<'static>> {
        let source = tree.source();
        let mut remaining = work
            .checked_sub(tree.diagnostics().len())
            .ok_or(CheckError::Work(0..source.len()))?;
        if let Some(error) = blocking_error(tree) {
            return Err(CheckError::Syntax(error.clone()));
        }
        let mut policy = Self {
            levels: BTreeMap::new(),
            len: source.len(),
        };
        for owner in tree.root().descendants_pruned(opaque) {
            let mut leading = None;
            let mut children = owner.children().peekable();
            let mut region = 0..0;
            for node in owner.child_nodes() {
                remaining = remaining
                    .checked_sub(1)
                    .ok_or_else(|| CheckError::Work(owner.range()))?;
                if node.kind() != NodeKind::Attribute {
                    continue;
                }
                remaining = remaining
                    .checked_sub(node.range().len())
                    .ok_or_else(|| CheckError::Work(node.range()))?;
                let Some(attr) = Attribute::cast(node, source) else {
                    continue;
                };
                let expression = matches!(
                    owner.kind(),
                    NodeKind::Aggregate | NodeKind::Expression | NodeKind::Postfix | NodeKind::Binary
                );
                let mut span = owner.range();
                if expression && !attr.inner {
                    let end = match leading {
                        Some(end) => end,
                        None => *leading.insert(leading_end(owner, &mut remaining)?),
                    };
                    let at = node.range().start;
                    // A leading attribute on an operand ends before the binary operator.
                    let operand = owner.kind() == NodeKind::Binary && at < end;
                    if operand || at >= end {
                        if !region.contains(&at) {
                            region = list_member(&mut children, at, operand, |range| {
                                remaining = remaining
                                    .checked_sub(1)
                                    .ok_or_else(|| CheckError::Work(range.clone()))?;
                                Ok::<_, CheckError<'static>>(())
                            })?;
                        }
                        span = region.clone();
                    }
                }
                let file = owner.kind() == NodeKind::File;
                let mut used = policy.record(attr, source, &span, file);
                attr.payloads(source, &mut |item| {
                    if active(item.range()) {
                        used |= policy.record(item, source, &span, file);
                    }
                });
                if used
                    && (span.is_empty()
                        || !expression && !supports_expectation(attr, owner, &mut leading, &mut remaining)?)
                {
                    return Err(CheckError::ExpectationScope(attr.range()));
                }
            }
        }
        // A later arm can precede the children of an earlier arm in the traversal.
        // Sort once, then link each entry to its nearest enclosing directive for this target.
        for entries in policy.levels.values_mut() {
            entries.sort_unstable_by_key(|s| (s.owner.start, s.marker.start));
            for i in 1..entries.len() {
                let mut parent = Some(i - 1);
                while let Some(j) = parent
                    && entries[j].owner.end <= entries[i].owner.start
                {
                    parent = entries[j].outer;
                }
                entries[i].outer = parent;
            }
        }
        Ok(policy)
    }

    fn record(&mut self, item: Attribute<'a>, source: &'a [u8], span: &Range<usize>, file: bool) -> bool {
        let Some(action) = directive(item) else {
            return false;
        };
        let mut used = false;
        item.lint_arguments(source, |name, marker| {
            // The scope of a rustc lint is its owner at each place.
            used |= !matches!(name, LintTarget::Rustc(_));
            let entries = self.levels.entry(name).or_default();

            if let Some(last) = entries.last_mut().filter(|s| s.owner == *span && s.file == file) {
                last.marker = marker;
                last.action = action.clone();
            } else {
                entries.push(Scope {
                    outer: None,
                    owner: span.clone(),
                    file,
                    marker,
                    action: action.clone(),
                });
            }
        });
        used
    }

    /// Query an original byte position in this file. Supply qualified rule and group names for this driver.
    /// For an operation, use the operator position. A leading operand can have its own attributes.
    /// Use the inherited level before source attributes. The compiler must validate forbidden overrides first.
    /// A position outside the file has no decision.
    pub fn at(&self, at: usize, rule: &str, groups: &[&str], inherited: Level) -> Option<Decision> {
        (at < self.len).then(|| self.resolve(Some(at), rule, groups, inherited))
    }

    /// Query the crate root. An outer attribute at byte zero affects only the first item.
    pub fn crate_level(&self, rule: &str, groups: &[&str], inherited: Level) -> Decision {
        self.resolve(None, rule, groups, inherited)
    }

    fn scope<'s>(&'s self, at: Option<usize>, name: LintTarget<'s>) -> Option<&'s Scope> {
        let entries = self.levels.get(&name)?;
        match at {
            Some(pos) => entries.get(enclosing(entries, pos)?),
            None => entries.first().filter(|s| s.file),
        }
    }

    fn resolve(&self, at: Option<usize>, rule: &str, groups: &[&str], inherited: Level) -> Decision {
        RulePolicy::new(rule, groups, inherited, Level::Warn)
            .select(self, 0, at)
            .decision()
            .1
    }
}
