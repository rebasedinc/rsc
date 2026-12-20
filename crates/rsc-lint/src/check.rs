//! Dispatch enabled attribute and syntax rules and apply scoped expectations during one tree walk.

pub(crate) mod imports;
pub(super) mod modules;
mod policy;

use std::ops::Range;

use rsc_syntax::{Element, Error, Kind, NodeKind, ParseDiagnostic, ParseError, SyntaxNode, SyntaxTree};

use self::imports::{Imports, leaves};
use self::modules::Inputs;
use crate::{
    EXPECTATION_INDEX, Finding, Form, Level, Origin, Pattern, Predicate, Rule, Rules, Work,
    attribute::{Attribute, trivia},
};

/// Per-request limits. Exhaustion returns an error and discards partial findings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Budget for node visits, attribute bytes, scope checks, diagnostics, predicate dispatch, comparisons, and replay.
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
    /// The highest priority error that prevents a clean parse. Source order breaks ties.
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
        /// The first source range beyond the limit.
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
    /// Checking the rule or applying its match would exceed the work budget.
    Work,
    /// Returning another finding would exceed the output budget.
    Findings,
}

impl<'a> Rule<'a> {
    fn limit(&self, limit: RuleLimit, range: Range<usize>) -> CheckError<'a> {
        CheckError::RuleLimit {
            limit,
            rule: self.name,
            origin: self.origin.clone(),
            range,
        }
    }
}

struct Expectation {
    rule: usize,
    scope: Range<usize>,
    marker: Range<usize>,
    previous: Option<usize>,
    fulfilled: bool,
}

// Keep effects in evaluation order. A scope closes after its last child, even when its marker precedes the child.
#[derive(Debug)]
pub(super) struct Event {
    at: usize,
    range: Range<usize>,
    effect: Effect,
}

#[derive(Clone, Copy, Debug)]
enum Effect {
    Directive(usize),
    Match(usize),
    Hidden { rule: usize, marker: usize },
    Unfulfilled(usize),
    ExternalModule,
}

impl Event {
    fn output(&self) -> Option<(usize, Option<usize>)> {
        match self.effect {
            Effect::Match(rule) => Some((rule, None)),
            Effect::Unfulfilled(target) => Some((EXPECTATION_INDEX, Some(target))),
            Effect::Directive(_) | Effect::ExternalModule | Effect::Hidden { .. } => None,
        }
    }

    pub(super) fn first_excess<'a>(events: &[Self], limit: usize, registry: &Rules<'a>) -> CheckError<'a> {
        let (event, index) = events
            .iter()
            .filter_map(|event| event.output().map(|(index, _)| (event, index)))
            .nth(limit)
            .expect("each completed finding has an event");
        registry.rules[index].limit(RuleLimit::Findings, event.range.clone())
    }

    fn relocated(&self, prior: &Range<usize>, start: usize) -> Self {
        let shift = |offset: usize| start + (offset - prior.start);
        let effect = match self.effect {
            // A marker inside the item still owns its match. Otherwise the new ancestors decide.
            Effect::Hidden { rule, marker } if prior.contains(&marker) => Effect::Hidden {
                rule,
                marker: shift(marker),
            },
            Effect::Hidden { rule, .. } => Effect::Match(rule),
            other => other,
        };
        Self {
            at: shift(self.at),
            range: shift(self.range.start)..shift(self.range.end),
            effect,
        }
    }
}

pub(super) enum Capture<'p> {
    None,
    File(&'p mut Vec<Event>),
    Module(&'p mut Inputs),
}

impl Capture<'_> {
    fn module(&mut self) -> Option<&mut Inputs> {
        match self {
            Self::Module(inputs) => Some(inputs),
            Self::File(_) | Self::None => None,
        }
    }
}

struct Scopes<'p, 'a> {
    registry: &'p Rules<'a>,
    remaining_findings: usize,
    findings: Vec<Finding<'a>>,
    capture: Capture<'p>,
    // Only scopes opened in this file can close at its byte offsets.
    base: usize,
    active: Vec<Expectation>,
    for_rule: Vec<Option<usize>>,
}

impl<'p, 'a> Scopes<'p, 'a> {
    fn new(registry: &'p Rules<'a>, limit: usize, capture: Capture<'p>) -> Self {
        Self {
            registry,
            remaining_findings: limit,
            findings: Vec::new(),
            capture,
            base: 0,
            active: Vec::new(),
            for_rule: Vec::new(),
        }
    }

    fn take_findings(&mut self) -> Vec<Finding<'a>> {
        let mut findings = std::mem::take(&mut self.findings);
        findings
            .sort_unstable_by(|a, b| (a.range.start, a.range.end, a.rule).cmp(&(b.range.start, b.range.end, b.rule)));
        findings
    }

    fn apply(&mut self, mut event: Event) -> Result<(), CheckError<'a>> {
        if let Effect::Directive(index) = event.effect
            && self.registry.rules[index].level == Level::Forbid
        {
            return Err(CheckError::ForbiddenExpectation(event.range));
        }
        if let Effect::Match(index) = event.effect
            && let Some(&Some(active)) = self.for_rule.get(index)
        {
            let expectation = &mut self.active[active];
            expectation.fulfilled = true;
            event.effect = Effect::Hidden {
                rule: index,
                marker: expectation.marker.start,
            };
        }
        if matches!(event.effect, Effect::ExternalModule) && !self.active.is_empty() {
            return Err(CheckError::ExternalModule(event.range));
        }
        if let Some((index, target)) = event.output() {
            let rule = &self.registry.rules[index];
            self.remaining_findings = self
                .remaining_findings
                .checked_sub(1)
                .ok_or_else(|| rule.limit(RuleLimit::Findings, event.range.clone()))?;
            self.findings.push(Finding {
                rule: rule.name,
                level: rule.level,
                message: rule.message,
                range: event.range.clone(),
                expected_rule: target.map(|i| self.registry.rules[i].name),
            });
        }
        if let Capture::File(events) = &mut self.capture {
            assert!(events.last().is_none_or(|last| last.at <= event.at));
            events.push(event);
        }
        Ok(())
    }

    fn close(&mut self, until: usize) -> Result<(), CheckError<'a>> {
        while self.active.len() > self.base
            && let Some(expectation) = self.active.pop_if(|e| e.scope.end <= until)
        {
            self.for_rule[expectation.rule] = expectation.previous;
            if !expectation.fulfilled && self.registry.rules[EXPECTATION_INDEX].level != Level::Allow {
                self.apply(Event {
                    at: expectation.scope.end - 1,
                    range: expectation.marker,
                    effect: Effect::Unfulfilled(expectation.rule),
                })?;
            }
        }
        Ok(())
    }

    fn add(&mut self, rule: usize, scope: Range<usize>, marker: Range<usize>) -> Result<(), CheckError<'a>> {
        if self.for_rule.is_empty() {
            self.for_rule.resize(self.registry.rules.len(), None);
        }
        let previous = self.for_rule[rule];
        if previous.is_some_and(|index| index >= self.base && self.active[index].scope == scope) {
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

    fn register(
        &mut self,
        name: (&str, &str),
        attr: Attribute<'_>,
        owner: SyntaxNode<'_>,
        leading: &mut Option<usize>,
        remaining: &mut usize,
    ) -> Result<(), CheckError<'a>> {
        let rules = self.registry;
        let marker = attr.range();
        let Some(&index) = rules.by_name.get(&name) else {
            return Err(CheckError::UnknownExpectation(marker));
        };
        if index == EXPECTATION_INDEX {
            return Err(CheckError::InvalidExpectation(marker));
        }
        // A later policy can remove or forbid a rule even when this directive produces no finding.
        self.apply(Event {
            at: owner.range().start,
            range: marker.clone(),
            effect: Effect::Directive(index),
        })?;
        let enabled = rules.rules[index].level != Level::Allow;
        if !enabled && !matches!(self.capture, Capture::Module(_)) {
            return Ok(());
        }
        let supported = supports_expectation(attr, owner, leading, remaining)?;
        if enabled && !supported {
            return Err(CheckError::ExpectationScope(marker));
        }
        if let Some(inputs) = self.capture.module() {
            inputs.expectation(index, owner.range(), marker, supported, enabled);
            return Ok(());
        }
        self.add(index, owner.range(), marker)
    }
}

pub(super) fn supports_expectation<'a>(
    attr: Attribute<'_>,
    owner: SyntaxNode<'_>,
    leading: &mut Option<usize>,
    remaining: &mut usize,
) -> Result<bool, CheckError<'a>> {
    let marker = attr.range();
    Ok(if attr.inner {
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
    })
}

pub(super) fn leading_end<'a>(owner: SyntaxNode<'_>, remaining: &mut usize) -> Result<usize, CheckError<'a>> {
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

/// Write the segments of a written path to `words`, without generic arguments.
fn segments<'t>(path: SyntaxNode<'_>, source: &'t [u8], words: &mut Vec<&'t [u8]>) {
    let mut depth = 0usize;
    for (kind, range) in path.tokens() {
        let text = &source[range];
        match text {
            b"<" => depth += 1,
            b">" => depth = depth.saturating_sub(1),
            _ if depth == 0 && matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword) => {
                words.push(text.strip_prefix(b"r#").unwrap_or(text));
            }
            _ => {}
        }
    }
}

/// The macro invocation, method call, call through a path or written path that `owner` is, with the range that a
/// finding reports. Write the segments of its path or its method name to `words`, without generic arguments.
fn written<'t>(owner: SyntaxNode<'_>, source: &'t [u8], words: &mut Vec<&'t [u8]>) -> Option<(Form, Range<usize>)> {
    words.clear();
    if owner.kind() == NodeKind::Path {
        segments(owner, source, words);
        return Some((Form::Path, owner.range()));
    }
    let mut children = owner.children().filter(|element| match element {
        Element::Token(kind, _) => !trivia(*kind),
        Element::Node(node) => node.kind() != NodeKind::Attribute,
    });
    let (Some(Element::Node(first)), Some(Element::Token(_, next))) = (children.next(), children.next()) else {
        return None;
    };
    match (owner.kind(), first.kind(), &source[next.clone()]) {
        (NodeKind::Postfix, NodeKind::Path, b"(") => {
            segments(first, source, words);
            Some((Form::Call, first.range()))
        }
        // The member access holds the receiver, the `.` operator and the method name.
        (NodeKind::Postfix, NodeKind::Postfix, b"(") => {
            let mut member = first
                .children()
                .skip_while(|e| !matches!(e, Element::Node(op) if op.kind() == NodeKind::Operator));
            let Some(Element::Node(op)) = member.next() else {
                return None;
            };
            let name = member.find_map(|e| match e {
                Element::Token(Kind::Ident | Kind::RawIdent, range) => Some(range),
                _ => None,
            });
            let name = name.filter(|_| op.text() == b".")?;
            let text = &source[name.clone()];
            words.push(text.strip_prefix(b"r#").unwrap_or(text));
            Some((Form::Method, name))
        }
        (_, NodeKind::Path, b"!") if owner.child_nodes().any(|n| n.kind() == NodeKind::TokenTree) => {
            segments(first, source, words);
            Some((Form::Macro, first.range().start..next.end))
        }
        _ => None,
    }
}

/// The deepest chain of macro calls whose arguments a rule reads, such as `vec![vec![x.unwrap()]]`.
const GROUP_DEPTH: usize = 32;

pub(super) fn opaque(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::Attribute | NodeKind::TokenTree)
}

// Recovery can report a grammar error before the defect that blocked parsing.
// The tree stays in source order. min_by_key keeps the first error at each priority.
pub(super) fn blocking_error<'a>(tree: &'a SyntaxTree<'_>) -> Option<&'a ParseDiagnostic> {
    tree.diagnostics().iter().filter(|d| d.rejects_parse()).min_by_key(|d| {
        (
            d.is_deferred(),
            match d.reason {
                ParseError::SizeLimit | ParseError::DepthLimit => 0,
                ParseError::Lexical(Error::InvalidUtf8) => 1,
                ParseError::Lexical(_) => 2,
                // A stray closer ends tokenization before Rust emits earlier unmatched openers.
                ParseError::Delimiter if matches!(tree.source().get(d.range.start), Some(b')' | b']' | b'}')) => 3,
                ParseError::Delimiter => 4,
                ParseError::Expected(_) | ParseError::RequiresFeature(_) => 5,
            },
        )
    })
}

impl<'a> Rules<'a> {
    /// Check authored attributes on a tree that the caller already holds.
    /// Findings use physical byte ranges in source order. Equal ranges sort by rule name.
    ///
    /// # Errors
    /// Returns a typed error for invalid syntax, an invalid expectation, or exhausted limits.
    pub fn check(&self, tree: &SyntaxTree<'_>, limits: Limits) -> Result<Vec<Finding<'a>>, CheckError<'a>> {
        self.evaluate(tree, limits, Capture::None, &mut Work::default(), |evaluation| {
            evaluation.walk(tree.root())
        })
    }

    /// Whether an edit changed a `use` binding that a rule of this policy can follow.
    pub(super) fn changed_imports(&self, previous: &SyntaxTree<'_>, tree: &SyntaxTree<'_>) -> bool {
        self.follows_imports()
            && !Imports::read(previous.root(), previous.source()).same(&Imports::read(tree.root(), tree.source()))
    }

    pub(super) fn evaluate<'t>(
        &self,
        tree: &'t SyntaxTree<'_>,
        limits: Limits,
        capture: Capture<'_>,
        work: &mut Work,
        walk: impl FnOnce(&mut Evaluation<'_, 'a, 't>) -> Result<(), CheckError<'a>>,
    ) -> Result<Vec<Finding<'a>>, CheckError<'a>> {
        if !self.needs_syntax() {
            return Ok(Vec::new());
        }
        let diagnostics = tree.diagnostics();
        let remaining = limits
            .work
            .checked_sub(diagnostics.len())
            .ok_or_else(|| CheckError::Work(tree.root().range()))?;
        if let Some(error) = blocking_error(tree) {
            return Err(CheckError::Syntax(error.clone()));
        }
        let mut evaluation = Evaluation {
            source: tree.source(),
            remaining,
            scopes: Scopes::new(self, limits.findings, capture),
            candidates: Vec::new(),
            words: Vec::new(),
            imports: if self.follows_imports() {
                Imports::read(tree.root(), tree.source())
            } else {
                Imports::default()
            },
            work,
        };
        walk(&mut evaluation)?;
        evaluation.finish()
    }
}

pub(super) struct Evaluation<'p, 'a, 't> {
    source: &'t [u8],
    pub(super) remaining: usize,
    scopes: Scopes<'p, 'a>,
    candidates: Vec<(Attribute<'t>, &'p [Pattern])>,
    /// The written segments of the current macro path, call path or method name.
    words: Vec<&'t [u8]>,
    /// The `use` bindings of the file's modules. Empty unless a rule follows imports.
    imports: Imports<'t>,
    work: &'p mut Work,
}

impl<'a, 't> Evaluation<'_, 'a, 't> {
    pub(super) fn walk(&mut self, root: SyntaxNode<'t>) -> Result<(), CheckError<'a>> {
        // A macro group is opaque in the tree. Its expression follows the path of its call in source order.
        let mut groups = Vec::new();
        for owner in root.descendants_pruned(opaque) {
            for group in groups.extract_if(.., |g: &mut SyntaxNode<'t>| g.range().start < owner.range().start) {
                self.group(group, 0, GROUP_DEPTH)?;
            }
            self.visit(owner)?;
            if self.reads_groups(owner) {
                groups.extend(owner.child_nodes().filter(|n| n.kind() == NodeKind::TokenTree));
            }
        }
        for group in groups {
            self.group(group, 0, GROUP_DEPTH)?;
        }
        Ok(())
    }

    // Whether a syntax rule reads the macro group of `owner`, such as the arguments of a macro call.
    pub(super) fn reads_groups(&self, owner: SyntaxNode<'_>) -> bool {
        !self.scopes.registry.by_syntax.is_empty() && owner.child_nodes().any(|n| n.kind() == NodeKind::TokenTree)
    }

    // The expression in a macro group, such as the arguments of `println!`, `assert!` or `vec!`, at `base` in the file.
    // A macro call in it takes its own group after its path. A group that holds no expression stays opaque.
    pub(super) fn group(&mut self, group: SyntaxNode<'_>, base: usize, depth: usize) -> Result<(), CheckError<'a>> {
        let base = base + group.range().start;
        let source = self.source;
        let (Some(depth), Some(text)) = (depth.checked_sub(1), source.get(base..base + group.range().len())) else {
            return Ok(());
        };
        let Some(tree) = group.parse_expression() else {
            return Ok(());
        };
        let mut nested = Vec::new();
        for owner in tree.root().descendants_pruned(opaque) {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or_else(|| CheckError::Work(base..base + text.len()))?;
            for inner in nested.extract_if(.., |g: &mut SyntaxNode<'_>| g.range().start < owner.range().start) {
                self.group(inner, base, depth)?;
            }
            if owner.kind() == NodeKind::Path && !self.scopes.registry.paths() {
                continue;
            }
            let Some((form, range)) = written(owner, text, &mut self.words) else {
                continue;
            };
            let range = base + range.start..base + range.end;
            if form != Form::Method {
                self.imports.expand(range.start, &mut self.words);
            }
            self.matched(base + owner.range().start, form, range)?;
            if form == Form::Macro {
                nested.extend(owner.child_nodes().filter(|n| n.kind() == NodeKind::TokenTree));
            }
        }
        for inner in nested {
            self.group(inner, base, depth)?;
        }
        Ok(())
    }

    fn enter(&mut self, owner: SyntaxNode<'t>) -> Result<(), CheckError<'a>> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| CheckError::Work(owner.range()))?;
        if !self.scopes.active.is_empty() {
            self.scopes.close(owner.range().start)?;
        }
        Ok(())
    }

    pub(super) fn visit(&mut self, owner: SyntaxNode<'t>) -> Result<(), CheckError<'a>> {
        self.inspect(owner)?;
        for i in 0..self.candidates.len() {
            let (attr, matching) = self.candidates[i];
            if let Some(inputs) = self.scopes.capture.module() {
                inputs.attribute(
                    owner.range().start,
                    attr,
                    self.source,
                    self.scopes.registry,
                    &mut self.remaining,
                    self.work,
                )?;
            } else {
                self.dispatch(owner, attr, matching, &[])?;
            }
        }
        if !self.scopes.registry.by_syntax.is_empty() {
            self.syntax(owner)?;
        }
        // A declaration's own attributes precede the child file in evaluation order.
        if let Some(inputs) = self.scopes.capture.module()
            && external_module(owner, self.source, &mut self.remaining)?
        {
            inputs.child(owner.range());
        }
        Ok(())
    }

    fn inspect(&mut self, owner: SyntaxNode<'t>) -> Result<(), CheckError<'a>> {
        self.enter(owner)?;
        self.work.visited_items += usize::from(owner.kind() == NodeKind::Item);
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
            self.candidate(attr);
            if let Some(name) = attr
                .expectation(source)
                .map_err(|()| CheckError::InvalidExpectation(node.range()))?
            {
                // A native directive must never fulfill itself.
                self.scopes
                    .register(name, attr, owner, &mut leading, &mut self.remaining)?;
            } else if !self.scopes.registry.by_payload.is_empty() || matches!(self.scopes.capture, Capture::Module(_)) {
                // A detached module can acquire a conditional rule after its source has left scope.
                attr.payloads(source, &mut |payload| self.candidate(payload));
            }
        }
        if (matches!(self.scopes.capture, Capture::File(_)) || !self.scopes.active.is_empty())
            && external_module(owner, source, &mut self.remaining)?
        {
            self.scopes.apply(Event {
                at: owner.range().start,
                range: owner.range(),
                effect: Effect::ExternalModule,
            })?;
        }
        Ok(())
    }

    // A syntax match belongs to its owner, after the owner's attributes. A module records each use for any policy.
    fn syntax(&mut self, owner: SyntaxNode<'t>) -> Result<(), CheckError<'a>> {
        // A path occurs at each name. Only a policy with path rules reads them.
        let paths = self.scopes.registry.paths();
        if owner.kind() == NodeKind::Path && !paths {
            return Ok(());
        }
        if owner.kind() == NodeKind::Item && paths {
            for (words, range, _) in leaves(owner, self.source) {
                self.words = words;
                self.matched(owner.range().start, Form::Path, range)?;
            }
        }
        let Some((form, range)) = written(owner, self.source, &mut self.words) else {
            return Ok(());
        };
        if form != Form::Method {
            self.imports.expand(range.start, &mut self.words);
        }
        self.matched(owner.range().start, form, range)
    }

    fn matched(&mut self, at: usize, form: Form, range: Range<usize>) -> Result<(), CheckError<'a>> {
        let registry = self.scopes.registry;
        if let Some(inputs) = self.scopes.capture.module() {
            return inputs.syntax(at, (form, range), &self.words, registry, &mut self.remaining);
        }
        for rule in registry.syntax(form, &self.words) {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or_else(|| registry.rules[rule].limit(RuleLimit::Work, range.clone()))?;
            self.work.predicates += 1;
            self.scopes.apply(Event {
                at,
                range: range.clone(),
                effect: Effect::Match(rule),
            })?;
        }
        Ok(())
    }

    fn candidate(&mut self, attr: Attribute<'t>) {
        let registry = self.scopes.registry;
        if matches!(self.scopes.capture, Capture::Module(_)) {
            self.candidates.push((attr, &[]));
        } else if let Some(slot) = registry.slot(attr.name, attr.conditional) {
            self.candidates.push((attr, &registry.patterns[slot].all));
        }
    }

    // Merge fresh predicates and retained matches in declaration order, before applying the output limit.
    fn dispatch(
        &mut self,
        owner: SyntaxNode<'t>,
        attr: Attribute<'t>,
        patterns: &[Pattern],
        retained: &[usize],
    ) -> Result<(), CheckError<'a>> {
        let mut arguments = None;
        let mut fresh = patterns.iter().peekable();
        let mut hits = retained.iter().copied().peekable();
        // Each step consumes one entry from one of the two slices.
        loop {
            let index = if let Some(hit) = hits.next_if(|&i| fresh.peek().is_none_or(|p| i < p.rule)) {
                hit
            } else if let Some(pattern) = fresh.next() {
                let rule = &self.scopes.registry.rules[pattern.rule];
                self.remaining = self
                    .remaining
                    .checked_sub(1)
                    .ok_or_else(|| rule.limit(RuleLimit::Work, attr.range()))?;
                self.work.predicates += usize::from(matches!(rule.origin, Origin::Workspace { .. }));
                if pattern.predicate != Predicate::Any
                    && !pattern
                        .predicate
                        .matches(*arguments.get_or_insert_with(|| attr.arguments(self.source)))
                {
                    continue;
                }
                pattern.rule
            } else {
                break;
            };
            self.scopes.apply(Event {
                at: owner.range().start,
                range: attr.range(),
                effect: Effect::Match(index),
            })?;
        }
        Ok(())
    }

    pub(super) fn reuse_item(&mut self, item: SyntaxNode<'t>) -> Result<(), CheckError<'a>> {
        self.enter(item)?;
        self.work.reused_items += 1;
        Ok(())
    }

    pub(super) fn reuse_events(
        &mut self,
        item: Range<usize>,
        prior: Range<usize>,
        events: &[Event],
    ) -> Result<(), CheckError<'a>> {
        let first = events.partition_point(|e| e.at < prior.start);
        for event in events[first..].iter().take_while(|e| e.at < prior.end) {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or_else(|| CheckError::Work(item.clone()))?;
            // Enclosing scopes can close at the same byte. Only the item's own markers move with it.
            if prior.contains(&event.range.start) {
                self.scopes.apply(event.relocated(&prior, item.start))?;
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Vec<Finding<'a>>, CheckError<'a>> {
        self.scopes.close(usize::MAX)?;
        Ok(self.scopes.take_findings())
    }
}
