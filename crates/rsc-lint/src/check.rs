//! Dispatch enabled attribute rules and apply scoped expectations during one tree walk.

use std::ops::Range;

use rsc_syntax::{Element, NodeKind, ParseDiagnostic, SyntaxNode, SyntaxTree};

use crate::{
    EXPECTATION_INDEX, Finding, Level, Origin, Pattern, Rule, Rules, Work,
    attribute::{Attribute, trivia},
};

/// Per-request limits. Exhaustion returns an error and discards partial findings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Maximum total of node visits, attribute bytes, scope checks, diagnostics, and dispatched predicates.
    pub work: usize,
    /// Maximum number of returned findings.
    pub findings: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            work: 8_000_000,
            findings: 16_384,
        }
    }
}

/// A source or policy error that prevents a complete answer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CheckError<'a> {
    /// The syntax tree contains a diagnostic that rejects a clean parse.
    Syntax(ParseDiagnostic),
    /// The caller's work budget was exhausted at this source range.
    Work(Range<usize>),
    /// The caller's work or output budget was exhausted while applying this rule.
    RuleLimit {
        /// The exhausted dimension.
        limit: RuleLimit,
        /// The qualified rule name.
        rule: &'a str,
        /// The definition responsible for this finding.
        origin: Origin<'a>,
        /// The first finding beyond the limit.
        range: Range<usize>,
    },
    /// The native expectation has invalid arguments.
    InvalidExpectation(Range<usize>),
    /// The syntax tree cannot establish the requested expectation scope.
    ExpectationScope(Range<usize>),
    /// Finishing an active expectation requires the named out-of-line module.
    ExternalModule(Range<usize>),
    /// The expectation names a rule outside the registry.
    UnknownExpectation(Range<usize>),
    /// The rule's effective level forbids an expectation.
    ForbiddenExpectation(Range<usize>),
    /// The same scope contains two expectations for this rule.
    DuplicateExpectation(Range<usize>),
}

/// A per-request budget that a named rule exhausted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleLimit {
    /// Dispatching another predicate would exceed the work budget.
    Work,
    /// Returning another finding would exceed the output budget.
    Findings,
}

fn report<'a>(
    findings: &mut Vec<Finding<'a>>,
    limit: usize,
    rule: &Rule<'a>,
    range: Range<usize>,
    expected_rule: Option<&'a str>,
) -> Result<(), CheckError<'a>> {
    if findings.len() == limit {
        return Err(CheckError::RuleLimit {
            limit: RuleLimit::Findings,
            rule: rule.name,
            origin: rule.origin.clone(),
            range,
        });
    }
    findings.push(Finding {
        rule: rule.name,
        level: rule.level,
        message: rule.message,
        range,
        expected_rule,
    });
    Ok(())
}

struct Expectation {
    rule: usize,
    scope: Range<usize>,
    marker: Range<usize>,
    previous: Option<usize>,
    fulfilled: bool,
}

#[derive(Default)]
struct Scopes {
    active: Vec<Expectation>,
    for_rule: Vec<Option<usize>>,
}

impl Scopes {
    fn matched<'a>(
        &mut self,
        index: usize,
        rule: &Rule<'a>,
        range: Range<usize>,
        findings: &mut Vec<Finding<'a>>,
        limit: usize,
    ) -> Result<(), CheckError<'a>> {
        if let Some(&Some(active)) = self.for_rule.get(index) {
            self.active[active].fulfilled = true;
            Ok(())
        } else {
            report(findings, limit, rule, range, None)
        }
    }

    fn close<'a>(
        &mut self,
        until: usize,
        rules: &Rules<'a>,
        findings: &mut Vec<Finding<'a>>,
        limit: usize,
    ) -> Result<(), CheckError<'a>> {
        while let Some(expectation) = self.active.pop_if(|e| e.scope.end <= until) {
            self.for_rule[expectation.rule] = expectation.previous;
            let builtin = &rules.rules[EXPECTATION_INDEX];
            if !expectation.fulfilled && builtin.level != Level::Allow {
                report(
                    findings,
                    limit,
                    builtin,
                    expectation.marker,
                    Some(rules.rules[expectation.rule].name),
                )?;
            }
        }
        Ok(())
    }

    fn add<'a>(&mut self, rule: usize, scope: Range<usize>, marker: Range<usize>) -> Result<(), CheckError<'a>> {
        let previous = self.for_rule[rule];
        if previous.is_some_and(|index| self.active[index].scope == scope) {
            return Err(CheckError::DuplicateExpectation(marker));
        }
        self.for_rule[rule] = Some(self.active.len());
        self.active.push(Expectation {
            rule,
            scope,
            marker,
            previous,
            fulfilled: false,
        });
        Ok(())
    }

    fn register<'a>(
        &mut self,
        name: (&str, &str),
        attr: Attribute<'_>,
        owner: SyntaxNode<'_>,
        leading: &mut Option<usize>,
        remaining: &mut usize,
        rules: &Rules<'a>,
    ) -> Result<(), CheckError<'a>> {
        let marker = attr.node.range();
        let Some(&index) = rules.by_name.get(&name) else {
            return Err(CheckError::UnknownExpectation(marker));
        };
        if index == EXPECTATION_INDEX {
            return Err(CheckError::InvalidExpectation(marker));
        }
        match rules.rules[index].level {
            Level::Allow => return Ok(()),
            Level::Forbid => return Err(CheckError::ForbiddenExpectation(marker)),
            Level::Warn | Level::Deny => {}
        }
        let supported = if attr.inner {
            matches!(owner.kind(), NodeKind::File | NodeKind::Item | NodeKind::Block)
        } else {
            let end = match *leading {
                Some(end) => end,
                None => {
                    let end = leading_end(owner, remaining)?;
                    *leading = Some(end);
                    end
                }
            };
            marker.end <= end
                && matches!(
                    owner.kind(),
                    NodeKind::Item | NodeKind::Field | NodeKind::Parameter | NodeKind::Statement
                )
        };
        if !supported {
            return Err(CheckError::ExpectationScope(marker));
        }
        if self.for_rule.is_empty() {
            self.for_rule.resize(rules.rules.len(), None);
        }
        self.add(index, owner.range(), marker)
    }
}

fn leading_end<'a>(owner: SyntaxNode<'_>, remaining: &mut usize) -> Result<usize, CheckError<'a>> {
    for element in owner.children() {
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| CheckError::Work(owner.range()))?;
        match element {
            Element::Node(child) if child.kind() == NodeKind::Attribute => {}
            Element::Token(kind, _) if trivia(kind) => {}
            Element::Node(child) => return Ok(child.range().start),
            Element::Token(_, span) => return Ok(span.start),
        }
    }
    Ok(owner.range().end)
}

fn external_module<'a>(owner: SyntaxNode<'_>, source: &[u8], remaining: &mut usize) -> Result<bool, CheckError<'a>> {
    if owner.kind() != NodeKind::Item || !owner.text().ends_with(b";") {
        return Ok(false);
    }
    for element in owner.children() {
        *remaining = remaining
            .checked_sub(1)
            .ok_or_else(|| CheckError::Work(owner.range()))?;
        match element {
            Element::Node(child) if matches!(child.kind(), NodeKind::Attribute | NodeKind::Visibility) => {}
            Element::Token(kind, _) if trivia(kind) => {}
            Element::Token(_, range) => match &source[range] {
                b"unsafe" => {}
                word => return Ok(word == b"mod"),
            },
            Element::Node(_) => return Ok(false),
        }
    }
    Ok(false)
}

pub(super) fn owners(node: SyntaxNode<'_>) -> impl Iterator<Item = SyntaxNode<'_>> {
    node.descendants_pruned(|kind| matches!(kind, NodeKind::Attribute | NodeKind::TokenTree))
}

impl<'a> Rules<'a> {
    /// Check authored attributes on a tree that the caller already holds.
    /// Findings use physical byte ranges in source order. Equal ranges sort by rule name.
    ///
    /// # Errors
    /// Returns a typed error for invalid syntax, an invalid expectation, or exhausted limits.
    pub fn check(&self, tree: &SyntaxTree<'_>, limits: Limits) -> Result<Vec<Finding<'a>>, CheckError<'a>> {
        self.evaluate(tree, limits, owners(tree.root()), Vec::new(), &mut Work::default())
    }

    pub(super) fn evaluate<'t>(
        &self,
        tree: &'t SyntaxTree<'_>,
        limits: Limits,
        owners: impl Iterator<Item = SyntaxNode<'t>>,
        findings: Vec<Finding<'a>>,
        work: &mut Work,
    ) -> Result<Vec<Finding<'a>>, CheckError<'a>> {
        if !self.needs_syntax() {
            return Ok(findings);
        }
        let remaining = limits
            .work
            .checked_sub(tree.diagnostics().len())
            .ok_or_else(|| CheckError::Work(tree.root().range()))?;
        if let Some(error) = tree.diagnostics().iter().find(|d| d.rejects_parse()) {
            return Err(CheckError::Syntax(error.clone()));
        }
        let mut evaluation = Evaluation {
            registry: self,
            source: tree.source(),
            remaining,
            limit: limits.findings,
            scopes: Scopes::default(),
            candidates: Vec::new(),
            findings,
            work,
        };
        for owner in owners {
            evaluation.visit(owner)?;
        }
        evaluation.finish()
    }
}

struct Evaluation<'p, 'a, 't> {
    registry: &'p Rules<'a>,
    source: &'t [u8],
    remaining: usize,
    limit: usize,
    scopes: Scopes,
    candidates: Vec<(Attribute<'t>, &'p [Pattern])>,
    findings: Vec<Finding<'a>>,
    work: &'p mut Work,
}

impl<'a, 't> Evaluation<'_, 'a, 't> {
    fn visit(&mut self, owner: SyntaxNode<'t>) -> Result<(), CheckError<'a>> {
        self.work.visited_items += usize::from(owner.kind() == NodeKind::Item);
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| CheckError::Work(owner.range()))?;
        if !self.scopes.active.is_empty() {
            self.scopes
                .close(owner.range().start, self.registry, &mut self.findings, self.limit)?;
        }
        let source = self.source;
        let mut leading = None;

        self.candidates.clear();
        for node in owner.child_nodes() {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or_else(|| CheckError::Work(owner.range()))?;
            if node.kind() != NodeKind::Attribute {
                continue;
            }
            self.remaining = self
                .remaining
                .checked_sub(node.range().len())
                .ok_or_else(|| CheckError::Work(node.range()))?;
            let Some(attr) = Attribute::cast(node, source) else {
                continue;
            };
            if let Some(name) = attr
                .expectation(source)
                .map_err(|()| CheckError::InvalidExpectation(node.range()))?
            {
                self.scopes
                    .register(name, attr, owner, &mut leading, &mut self.remaining, self.registry)?;
            }
            if let Some(matching) = self.registry.by_attribute.get(attr.name) {
                self.candidates.push((attr, matching));
            }
        }
        if !self.scopes.active.is_empty() && external_module(owner, source, &mut self.remaining)? {
            return Err(CheckError::ExternalModule(owner.range()));
        }
        for (attr, matching) in &self.candidates {
            let mut reason = None;
            for pattern in matching.iter() {
                let index = pattern.rule;
                let rule = &self.registry.rules[index];
                self.remaining = self.remaining.checked_sub(1).ok_or_else(|| CheckError::RuleLimit {
                    limit: RuleLimit::Work,
                    rule: rule.name,
                    origin: rule.origin.clone(),
                    range: attr.node.range(),
                })?;
                self.work.predicates += 1;
                if pattern.without_reason && *reason.get_or_insert_with(|| attr.has_reason(source)) {
                    continue;
                }
                self.scopes
                    .matched(index, rule, attr.node.range(), &mut self.findings, self.limit)?;
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<Finding<'a>>, CheckError<'a>> {
        self.scopes
            .close(usize::MAX, self.registry, &mut self.findings, self.limit)?;
        self.findings
            .sort_unstable_by(|a, b| (a.range.start, a.range.end, a.rule).cmp(&(b.range.start, b.range.end, b.rule)));
        Ok(self.findings)
    }
}
