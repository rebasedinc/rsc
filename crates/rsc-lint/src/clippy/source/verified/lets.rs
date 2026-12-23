//! The `let` statements that a block does not need: `redundant_locals` and `needless_late_init`.

use super::*;
use rsc_analysis::{LocalKind, Typed};

const LATE: &str = "clippy::needless_late_init";

/// The most `let` values that one answer follows.
const STEPS: usize = 16;

/// Check the blocks of one function. `grouped` is the setting `check-grouped-late-init`.
pub(super) fn check(f: Node<'_>, typed: &Typed<'_, '_>, grouped: bool, out: &mut Output) {
    let Some(body) = child(f, N::Block) else { return };
    if typed.locals().partial() {
        return;
    }
    let lets = Lets { f, typed };
    for block in body
        .descendants_pruned(|k| k == N::Item)
        .filter(|n| n.kind() == N::Block)
    {
        let statements: Vec<_> = block.child_nodes().filter(|s| s.kind() == N::Statement).collect();
        let mut groups: Vec<Group<'_>> = Vec::new();
        for (i, s) in statements.iter().enumerate().filter(|(_, s)| word(**s, "let")) {
            if word(*s, "=") {
                lets.redundant(*s, out);
            } else if let Some(rest) = statements.get(i + 1..) {
                lets.late(*s, rest, &mut groups, out);
            }
        }
        if grouped {
            for group in &groups {
                together(group, out);
            }
        }
    }
}

struct Lets<'x, 't, 'a> {
    f: Node<'x>,
    typed: &'x Typed<'t, 'a>,
}

/// An assignment of a local: the local, the value, and the bytes of the assignment with its semicolon.
struct Assignment<'x> {
    local: usize,
    value: Node<'x>,
    span: Span,
}

/// The first statement that uses a late local.
struct Usage<'x> {
    statement: Span,
    value: Node<'x>,
    open: bool,
}

/// Branches that assign several late locals together: the statement, the assignments of each branch from the last one
/// to the first one, and the declarations.
struct Group<'x> {
    usage: Usage<'x>,
    branches: Vec<Vec<Assignment<'x>>>,
    declarations: Vec<(usize, Node<'x>)>,
}

impl<'x> Lets<'x, '_, '_> {
    // `let x = x;` repeats a binding with the same mutability.
    fn redundant(&self, s: Node<'x>, out: &mut Output) {
        let locals = self.typed.locals();
        let Some((pattern, value)) = binding(s).map(|(p, v)| (p, bare(v))) else {
            return;
        };
        let text = src(pattern);
        let mutable = text.starts_with("mut ");
        let name = text.strip_prefix("mut ").unwrap_or(text).trim();
        if !identifier(value) || name != src(value) || child(s, N::Type).is_some() || word(s, "else") {
            return;
        }
        let Some(local) = locals.at(value.range().start).and_then(|i| locals.get(i)) else {
            return;
        };
        if !matches!(local.kind, LocalKind::Parameter | LocalKind::Binding) {
            return;
        }
        let inside = |n: &Node<'_>, at: usize| n.range().contains(&at);
        let scope = |at: usize| {
            let blocks = self.f.descendants().filter(|n| n.kind() == N::Block && inside(n, at));
            blocks.last().map(|b| b.range())
        };
        if mutable != mutable_name(self.f, &local.name)
            || mutable && scope(local.name.start) != scope(s.range().start)
            || self.keeps_order(value, STEPS) != Some(true)
        {
            return;
        }
        // A closure that takes the earlier binding by value needs the `let` for that.
        let owner = |n: &Node<'_>| n.kind() == N::Expression && (word(*n, "|") || word(*n, "async"));
        let closures = self.f.descendants().filter(|n| owner(n) && inside(n, s.range().start));
        if let Some(c) = closures.last()
            && !inside(&c, local.name.start)
            && (word(c, "move") || !self.typed.ty(value).is_some_and(|ty| self.typed.copy(&ty)))
        {
            return;
        }
        let prior = nodes(self.f, N::Pattern)
            .filter(|p| p.range().start <= local.name.start && local.name.end <= p.range().end)
            .last()
            .filter(|p| bound(*p).len() == 1)
            .map_or_else(|| local.name.clone(), |p| p.range());
        out.add(
            "clippy::redundant_locals",
            format!("redundant redefinition of a binding `{name}`"),
            declared(s),
        )
        .also(prior);
    }

    // Whether the time of the drop of a value cannot matter. A literal has no type here.
    fn keeps_order(&self, e: Node<'x>, steps: usize) -> Option<bool> {
        let steps = steps.checked_sub(1)?;
        let e = bare(e);
        if e.kind() == N::Literal || e.kind() == N::Prefix && one_literal(e) {
            return Some(true);
        }
        if let Some(significant) = self.typed.ty(e).and_then(|ty| self.typed.significant_drop(&ty)) {
            return Some(!significant);
        }
        if called(e) == Some("vec") {
            let group = child(e, N::TokenTree)?;
            let plain = group.child_nodes().next().is_none()
                && group.children().all(|c| match c {
                    Element::Token(Kind::Ident | Kind::RawIdent, r) => matches!(slice(group, r), "true" | "false"),
                    _ => true,
                });
            return plain.then_some(true);
        }
        match e.kind() {
            N::Path => {
                let locals = self.typed.locals();
                let value = locals.get(locals.at(e.range().start)?)?.value.clone()?;
                let value = self.f.descendants().find(|n| n.range() == value)?;
                self.keeps_order(value, steps)
            }
            // The owners of the standard library free memory only.
            N::Postfix => ["Box::new", "Rc::new", "Arc::new", "Some"]
                .iter()
                .find_map(|c| direct_call(e, c))
                .and_then(|v| self.keeps_order(v, steps)),
            _ => None,
        }
    }

    // `let x;` whose first use assigns it.
    fn late(&self, s: Node<'x>, rest: &[Node<'x>], groups: &mut Vec<Group<'x>>, out: &mut Output) {
        let locals = self.typed.locals();
        let Some(pattern) = child(s, N::Pattern).filter(|p| first(*p).is_some_and(identifier) && one(*p).is_some())
        else {
            return;
        };
        let Some(local) = locals.at(pattern.range().start) else {
            return;
        };
        let used = |n: &Node<'_>| locals.within(n.range()).any(|(_, l)| l == local);
        let Some(at) = rest.iter().position(used) else { return };
        let (Some(between), Some(&statement)) = (rest.get(..at), rest.get(at)) else {
            return;
        };
        // Another configuration can have another first use.
        if rest.iter().take(at + 1).any(|t| {
            t.child_nodes()
                .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[cfg"))
        }) || word(statement, "let")
        {
            return;
        }
        let Some(value) = statement.child_nodes().find(|c| c.kind() != N::Attribute) else {
            return;
        };
        let usage = Usage {
            statement: value.range().start..statement.range().end,
            value,
            open: !word(statement, ";"),
        };
        // The declarations of a group move together. The pinned rule compares their drop order only before a statement.
        let last = usage.open && at + 1 == rest.len();
        let joins = |branches: &[Vec<Assignment<'x>>]| {
            let grouped = |s: &Node<'x>| {
                let late = child(*s, N::Pattern).and_then(|p| locals.at(p.range().start));
                branches.iter().flatten().any(|a| Some(a.local) == late)
            };
            last && between.iter().all(grouped) || self.moves(local, branches, between)
        };
        if let Some(group) = groups.iter_mut().find(|g| g.usage.value.range() == value.range()) {
            if joins(&group.branches) {
                group.declarations.push((local, s));
            }
            return;
        }
        let head = |end: usize| slice(s, declared(s).start..end);
        let head = head(child(s, N::Type).unwrap_or(pattern).range().end);
        if let Some(a) = self.assignment(value, value.range()).filter(|a| a.local == local) {
            let (span, text) = (a.span.clone(), format!("{head} = {}", src(a.value)));
            if self.moves(local, &[vec![a]], between) {
                out.add(LATE, "unneeded late initialization", declared(s))
                    .also(span.clone())
                    .parts(MACHINE, vec![(declared(s), String::new()), (span, text)]);
            }
            return;
        }
        let Some(ends) = ends(value) else { return };
        let mut branches: Vec<Vec<Assignment<'_>>> = Vec::new();
        for end in ends {
            if never(end, usage.open) {
                continue;
            }
            let Some(group) = self.assignments(end) else { return };
            let same = branches.last().is_none_or(|last| {
                last.len() == group.len() && last.iter().zip(&group).all(|(a, b)| a.local == b.local)
            });
            if !same {
                return;
            }
            branches.push(group);
        }
        let Some(assigned) = branches.first() else { return };
        if assigned.len() > 1 {
            if joins(&branches) {
                groups.push(Group {
                    usage,
                    branches,
                    declarations: vec![(local, s)],
                });
            }
            return;
        }
        if assigned.first().is_none_or(|a| a.local != local) || !self.moves(local, &branches, between) {
            return;
        }
        let mut parts = Vec::new();
        for a in branches.iter().flatten() {
            parts.push((a.span.start..a.value.range().start, String::new()));
            if a.value.range().end != a.span.end {
                parts.push((a.value.range().end..a.span.end, String::new()));
            }
        }
        parts.push((declared(s), String::new()));
        parts.push((usage.statement.start..usage.statement.start, format!("{head} = ")));
        if usage.open {
            parts.push((usage.statement.end..usage.statement.end, ";".into()));
        }
        out.add(LATE, "unneeded late initialization", declared(s))
            .parts(MACHINE, parts);
    }

    // Whether the declaration of a local can move over the statements between. Two values whose drop has an effect keep
    // their order. The assignments of the branches give the types of the late locals.
    fn moves(&self, local: usize, branches: &[Vec<Assignment<'x>>], between: &[Node<'x>]) -> bool {
        let simple = |local: usize| {
            let mut values = branches.iter().flatten().filter(|a| a.local == local);
            values.any(|a| self.keeps_order(a.value, STEPS) == Some(true))
        };
        simple(local)
            || between.iter().filter(|s| word(**s, "let")).all(|s| {
                let names = child(*s, N::Pattern).map(bound).unwrap_or_default();
                let value = binding(*s).filter(|_| names.len() == 1).map(|(_, v)| v);
                names.is_empty()
                    || value.is_some_and(|v| self.keeps_order(v, STEPS) == Some(true))
                    || names.iter().all(|(name, at)| {
                        word(*at, "@")
                            || self.typed.locals().at(name.start).is_some_and(simple)
                            || self
                                .typed
                                .place(name.start, slice(*s, name.clone()), &[])
                                .is_some_and(|ty| self.typed.significant_drop(&ty) == Some(false))
                    })
            })
    }

    fn assignment(&self, e: Node<'x>, span: Span) -> Option<Assignment<'x>> {
        let [to, operator, value] = binary(bare(e)).filter(|_| bare(e).kind() == N::Binary)?;
        let to = bare(to);
        let local = (src(operator) == "=" && to.kind() == N::Path && identifier(to))
            .then(|| self.typed.locals().at(to.range().start))??;
        Some(Assignment { local, value, span })
    }

    // The assignments at the end of a branch, from the last one to the first one.
    fn assignments(&self, branch: Node<'x>) -> Option<Vec<Assignment<'x>>> {
        let block = bare(branch);
        if block.kind() != N::Block {
            return self.assignment(branch, branch.range()).map(|a| vec![a]);
        }
        let statements: Vec<_> = block.child_nodes().filter(|s| s.kind() != N::Attribute).collect();
        let value = |s: Node<'x>| one(s).filter(|_| s.kind() == N::Statement && !word(s, "let"));
        let last = *statements.last()?;
        if !word(last, ";") {
            let end = value(last)?;
            return self.assignment(end, end.range()).map(|a| vec![a]);
        }
        let mut found = Vec::new();
        // A value that reads a later local cannot join the group.
        let mut used = Vec::new();
        for s in statements.into_iter().rev() {
            let next = value(s).and_then(|e| self.assignment(e, s.range()));
            let Some(a) = next.filter(|a| !used.contains(&a.local)) else {
                break;
            };
            used.push(a.local);
            used.extend(self.typed.locals().within(a.value.range()).map(|(_, l)| l));
            found.push(a);
        }
        (!found.is_empty()).then_some(found)
    }
}

// Several late locals that the same branches assign become one tuple.
fn together(group: &Group<'_>, out: &mut Output) {
    let Some(assigned) = group.branches.first() else { return };
    let mut parts = Vec::new();
    let mut names = Vec::new();
    for a in assigned {
        // A stated type would need a type for the tuple.
        let Some((_, s)) = group
            .declarations
            .iter()
            .find(|(local, s)| *local == a.local && child(*s, N::Type).is_none())
        else {
            return;
        };
        names.push(child(*s, N::Pattern).map(src).unwrap_or_default());
        parts.push((declared(*s), String::new()));
    }
    for branch in &group.branches {
        let (Some(first), Some(last)) = (branch.last(), branch.first()) else {
            return;
        };
        let values: Vec<_> = branch.iter().rev().map(|a| src(a.value)).collect();
        parts.push((first.span.start..last.span.end, format!("({})", values.join(", "))));
    }
    names.reverse();
    let at = &group.usage.statement;
    parts.push((at.start..at.start, format!("let ({}) = ", names.join(", "))));
    if group.usage.open {
        parts.push((at.end..at.end, ";".into()));
    }
    out.add(LATE, "unneeded late initialization", at.clone())
        .parts(MACHINE, parts);
}

// The ends of the branches of an `if` with each `else`, or the arms of a `match`. A pattern in a condition binds names
// that the pinned rule does not follow.
fn ends(e: Node<'_>) -> Option<Vec<Node<'_>>> {
    let e = bare(e);
    if word(e, "match") && first(e).is_some_and(|value| value.range().start > e.range().start) {
        let arms = e.child_nodes().skip(1);
        return Some(
            arms.filter(|c| !matches!(c.kind(), N::Pattern | N::Condition | N::Attribute))
                .collect(),
        );
    }
    let mut ends = Vec::new();
    let mut next = e;
    // The parser limits the length of a chain.
    while let Some((test, then, Some(other))) = branches(next) {
        if test
            .descendants()
            .any(|n| n.kind() == N::Let && !nodes(test, N::Expression).any(|c| closure(c) && within(c, n)))
        {
            return None;
        }
        ends.push(then);
        next = other;
    }
    if ends.is_empty() {
        return None;
    }
    ends.push(next);
    Some(ends)
}

fn within(outer: Node<'_>, n: Node<'_>) -> bool {
    outer.range().start <= n.range().start && n.range().end <= outer.range().end
}

fn one_literal(e: Node<'_>) -> bool {
    references::prefix(e).is_some_and(|(o, v)| matches!(o, "-" | "!") && v.kind() == N::Literal)
}

// Whether the name in the pattern has a `mut` of its own. The `mut` of `ref mut` and `&mut` belongs to the reference.
fn mutable_name(f: Node<'_>, name: &Span) -> bool {
    slice(f, 0..name.start)
        .trim_end()
        .strip_suffix("mut")
        .is_some_and(|before| {
            !before.ends_with(|c: char| c == '&' || c == '_' || c.is_alphanumeric())
                && !before.trim_end().ends_with("ref")
        })
}

// Whether the type of a branch is `!`. The value at the end of a block takes the type that the place of the block
// expects: the unit type for a statement without a semicolon, and before Rust 2024 also for another one.
fn never(branch: Node<'_>, open: bool) -> bool {
    let e = bare(branch);
    if e.kind() != N::Block {
        return diverges(e);
    }
    let end = e.child_nodes().last();
    let value = end.is_some_and(|s| s.kind() == N::Statement && !word(s, ";") && !word(s, "let"));
    diverges(e) && !(value && (open || e.edition() < rsc_syntax::Edition::E2024))
}

// Whether the control certainly never passes an expression: it leaves, or each of its branches leaves.
fn diverges(e: Node<'_>) -> bool {
    let e = bare(e);
    match e.kind() {
        N::Block => e.child_nodes().any(|s| {
            s.kind() == N::Statement
                && !word(s, "let")
                && child(s, N::Attribute).is_none()
                && one(s).is_some_and(diverges)
        }),
        N::Expression if called(e).is_some() => {
            matches!(called(e), Some("panic" | "todo" | "unimplemented" | "unreachable"))
        }
        N::Expression if closure(e) => false,
        N::Expression => {
            ["return", "break", "continue"].iter().any(|k| word(e, k))
                || word(e, "loop") && token(e, "break").is_none()
                || word(e, "unsafe") && first(e).is_some_and(diverges)
                || branches(e).is_some_and(|(_, then, other)| diverges(then) && other.is_some_and(diverges))
        }
        N::Postfix => ["std::process::exit", "process::exit"]
            .iter()
            .any(|c| direct_call(e, c).is_some()),
        _ => false,
    }
}
