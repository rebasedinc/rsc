//! rustc `unreachable_pub`: an item written `pub` that no other crate can reach.

use rsc_resolve::{Crate, Effective, Item, Owner, Visibility};

use super::{Element, Kind, MACHINE, N, Node, Report, Span, child, declared, slice};
use crate::{
    Level,
    attribute::trivia,
    catalog::{Entry, Provider},
};

/// The rule in the compiler. Only `warnings` groups it.
pub(super) const RULE: Entry<'static> = Entry {
    name: "unreachable_pub",
    default: Level::Allow,
    description: "`pub` items not reachable from crate root",
    groups: &[],
    provider: Provider::Clippy,
};

/// The keywords that stand before the name of an item.
const NAMED: &[&str] = &["enum", "macro_rules", "mod", "struct", "trait", "type", "union"];

/// Each report with the index of its file. Partial facts give none.
pub(super) fn run(facts: &Crate<'_>) -> Vec<(usize, Report)> {
    let mut out = Vec::new();
    if facts.partial().is_some() {
        return out;
    }
    for (file, (_, tree)) in facts.files().enumerate() {
        for node in tree.root().descendants().filter(|n| n.kind() == N::Item) {
            let (Some(item), Some(vis)) = (facts.item(file, node), child(node, N::Visibility)) else {
                continue;
            };
            // rustc reads items, foreign items and inherent members. The bound of the macros must leave them unreachable.
            if !matches!(item.owner, Owner::Module | Owner::Inherent)
                || item.nominal != Visibility::Public
                || item.largest.is_some_and(|e| e.reachable == Visibility::Public)
            {
                continue;
            }
            let mut report = Report::new(RULE.name, "unreachable `pub` item", definition(node));
            let scope = |effective| restriction(facts, item, effective);
            if scope(item.effective) == scope(item.largest) {
                report.edit(vis.range(), MACHINE, scope(item.effective));
            }
            if item.owner == Owner::Module {
                report.finding.advice = Some(("help", "or consider exporting it for use by other crates".into()));
            }
            out.push((file, report));
        }
    }
    out
}

/// rustc proposes `pub(super)` when the reachable scope is the parent of the item's module, other than the crate root.
fn restriction(facts: &Crate<'_>, item: Item, effective: Option<Effective>) -> &'static str {
    match effective.map(|e| e.reachable) {
        Some(Visibility::Restricted(m)) if m != 0 && facts.parent(item.module) == Some(m) => "pub(super)",
        _ => "pub(crate)",
    }
}

/// The definition range of rustc. It starts at the visibility and ends after the signature of a function, the type
/// of a constant, the bounds of a trait or the name and generics of another item. A `use` item has its path.
fn definition(node: Node<'_>) -> Span {
    let (start, full) = (declared(node).start, node.range().end);
    let tokens: Vec<(&str, Span)> = node
        .children()
        .filter_map(|c| match c {
            Element::Token(kind, range) if !trivia(kind) => Some((slice(node, range.clone()), range)),
            _ => None,
        })
        .collect();
    let has = |w: &str| tokens.iter().any(|t| t.0 == w);
    let end = |kind: N| child(node, kind).map(|c| c.range().end);
    if has("fn") {
        // The signature ends before the body, or with the semicolon of a declaration.
        let signature = node
            .children()
            .take_while(|c| !matches!(c, Element::Node(b) if b.kind() == N::Block))
            .filter_map(|c| match c {
                Element::Token(kind, range) if !trivia(kind) => Some(range.end),
                Element::Node(n) if n.kind() != N::Attribute => Some(n.range().end),
                Element::Token(..) | Element::Node(_) => None,
            })
            .last();
        return start..signature.unwrap_or(start);
    }
    if let Some(i) = tokens.iter().position(|t| t.0 == "use") {
        let path = tokens.get(i + 1..).unwrap_or_default();
        let begin = path.first().map_or(start, |t| t.1.start);
        let last = path
            .iter()
            .take_while(|t| !matches!(t.0, "{" | "*" | "as" | ";"))
            .filter(|t| t.0 != ":")
            .last();
        return begin..last.map_or(begin, |t| t.1.end);
    }
    if has("const") || has("static") {
        return start..end(N::Type).unwrap_or(full);
    }
    let name = if has("extern") {
        tokens.iter().rev().find(|t| t.0 != ";")
    } else {
        tokens.iter().skip_while(|t| !NAMED.contains(&t.0)).nth(1)
    };
    let close = if has("trait") { bounds(node) } else { None }.or_else(|| end(N::Generics));
    start..close.unwrap_or_else(|| name.map_or(full, |t| t.1.end))
}

// The end of the last bound of a trait before its `where` clause or its body. A lifetime is a bound.
fn bounds(node: Node<'_>) -> Option<usize> {
    let mut after = false;
    let mut last = None;
    for c in node.children() {
        match c {
            Element::Token(_, r) if slice(node, r.clone()) == ":" => after = true,
            Element::Token(_, r) if slice(node, r.clone()) == "{" => break,
            Element::Node(n) if n.kind() == N::Where => break,
            Element::Node(n) if after && n.kind() == N::Path => last = Some(n.range().end),
            Element::Token(Kind::Lifetime, r) if after => last = Some(r.end),
            Element::Token(..) | Element::Node(_) => {}
        }
    }
    last
}
