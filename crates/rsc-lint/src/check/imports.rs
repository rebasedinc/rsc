//! Read the `use` items of the modules of one file, so that a written path can name the item that it imports.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use rsc_analysis::{LocalKind, Locals};
use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

use crate::{Form, attribute::trivia};

// Skip visibility, attributes and the body. All ranges belong to the original file.
fn tokens(item: SyntaxNode<'_>) -> impl Iterator<Item = (Kind, Range<usize>)> {
    item.children().filter_map(|element| match element {
        Element::Token(kind, range) if !trivia(kind) => Some((kind, range)),
        Element::Token(..) | Element::Node(_) => None,
    })
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Space {
    Type,
    Value,
}

// A tuple or unit struct binds its name in both namespaces. A record struct binds only a type.
fn declared<'t>(item: SyntaxNode<'_>, source: &'t [u8], names: &mut BTreeSet<(Space, &'t [u8])>) {
    let mut words = tokens(item).map(|(kind, range)| (kind, &source[range]));
    let Some((_, kind)) = words.find(|(_, text)| {
        matches!(
            *text,
            b"fn" | b"const" | b"static" | b"struct" | b"enum" | b"union" | b"type" | b"mod" | b"trait"
        )
    }) else {
        return;
    };
    let Some((_, name)) = words.find(|(k, _)| matches!(k, Kind::Ident | Kind::RawIdent)) else {
        return;
    };
    let name = name.strip_prefix(b"r#").unwrap_or(name);
    if matches!(kind, b"fn" | b"const" | b"static") {
        names.insert((Space::Value, name));
    } else {
        names.insert((Space::Type, name));
        if kind == b"struct" && matches!(words.next(), Some((_, b"(" | b";"))) {
            names.insert((Space::Value, name));
        }
    }
}

/// One leaf of a `use` tree: its whole path, the range of its written segments and the name that it binds.
/// A glob binds `*`. A rename to `_` binds no name.
pub(crate) type Leaf<'t> = (Vec<&'t [u8]>, Range<usize>, Option<&'t [u8]>);

/// Each leaf of a `use` item. `self` in a group names the group's own path.
pub(crate) fn leaves<'t>(item: SyntaxNode<'_>, source: &'t [u8]) -> Vec<Leaf<'t>> {
    let mut out = Vec::new();
    let mut tokens = tokens(item);
    if tokens.next().is_none_or(|(_, range)| &source[range] != b"use") {
        return out;
    }
    let (mut path, mut groups, mut leaf, mut name, mut alias) =
        (Vec::new(), Vec::new(), None::<Range<usize>>, None, false);
    for (kind, range) in tokens {
        let text = &source[range.clone()];
        match text {
            b"{" => {
                groups.push(path.len());
                leaf = None;
            }
            b"*" => name = Some(&b"*"[..]),
            b"as" => (name, alias) = (None, true),
            b"," | b"}" | b";" => {
                if let Some(written) = leaf.take()
                    && !path.is_empty()
                {
                    out.push((path.clone(), written, name));
                }
                (name, alias) = (None, false);
                if text == b"}" {
                    groups.pop();
                }
                path.truncate(groups.last().copied().unwrap_or(0));
            }
            _ if matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword) => {
                let word = text.strip_prefix(b"r#").unwrap_or(text);
                if std::mem::take(&mut alias) {
                    name = Some(word);
                    continue;
                }
                leaf = Some(leaf.map_or(range.start, |written| written.start)..range.end);
                if text != b"self" || groups.last() != Some(&path.len()) {
                    path.push(word);
                }
                name = path.last().copied();
            }
            _ => {}
        }
    }
    out
}

// The name of an inline module, including one declared inside a block.
fn module<'t>(node: SyntaxNode<'_>, source: &'t [u8]) -> Option<&'t [u8]> {
    if node.kind() != NodeKind::Item {
        return None;
    }
    let mut words = tokens(node).map(|(_, r)| &source[r]);
    if words.next()? != b"mod" {
        return None;
    }
    let name = words.next()?;
    if words.next()? != b"{" {
        return None;
    }
    Some(name.strip_prefix(b"r#").unwrap_or(name))
}

// A parameter binds its name throughout the item, including its associated items.
fn bindings(owner: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if matches!(owner.kind(), NodeKind::Block | NodeKind::File) || module(owner, owner.source()).is_some() {
        Some(owner)
    } else if owner.kind() == NodeKind::Item {
        owner.child_nodes().find(|n| n.kind() == NodeKind::Generics)
    } else {
        None
    }
}

/// Bindings are visible throughout their scope, even before the declaration.
#[derive(Debug, PartialEq)]
struct Scope<'t> {
    block: bool,
    inherits: bool,
    module: Option<&'t [u8]>,
    names: BTreeMap<&'t [u8], Vec<&'t [u8]>>,
    declared: BTreeSet<(Space, &'t [u8])>,
}

impl<'t> Scope<'t> {
    fn read(body: SyntaxNode<'_>, source: &'t [u8]) -> Self {
        let block = matches!(body.kind(), NodeKind::Block | NodeKind::Generics);
        let module = module(body, source);
        let mut inherits = block;
        let mut names = BTreeMap::new();
        let items = || body.child_nodes().filter(|n| n.kind() == NodeKind::Item);
        for item in items() {
            for (path, _, binding) in leaves(item, source) {
                match binding {
                    Some(b"*") => inherits |= path == [&b"super"[..]],
                    Some(binding) => {
                        names.insert(binding, path);
                    }
                    None => {}
                }
            }
        }
        let mut local = BTreeSet::new();
        if body.kind() == NodeKind::Generics {
            for child in body.children() {
                let (space, range) = match child {
                    Element::Node(n) if n.kind() == NodeKind::TypeParameter => (Space::Type, n.range()),
                    // A const parameter has a direct name token. Its type and default have their own nodes.
                    Element::Token(Kind::Ident | Kind::RawIdent, r) => (Space::Value, r),
                    _ => continue,
                };
                let name = &source[range];
                local.insert((space, name.strip_prefix(b"r#").unwrap_or(name)));
            }
        } else if inherits || module.is_some() {
            for item in items() {
                declared(item, source, &mut local);
            }
        }
        Self {
            block,
            inherits,
            module,
            names,
            declared: local,
        }
    }
}

/// The walk visits nodes in source order. Retain only open scopes and the local facts they need.
#[derive(Debug)]
pub(crate) struct Imports<'t> {
    pub(crate) enabled: bool,
    type_at: Option<usize>,
    scopes: Vec<(usize, Scope<'t>)>,
    items: Vec<(SyntaxNode<'t>, Option<Locals>)>,
}

impl<'t> Imports<'t> {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            type_at: None,
            scopes: Vec::new(),
            items: Vec::new(),
        }
    }

    pub(super) fn enter(&mut self, owner: SyntaxNode<'_>, source: &'t [u8]) {
        if !self.enabled {
            return;
        }
        // A record literal or type starts at its path. The walk visits the enclosing node first.
        if matches!(owner.kind(), NodeKind::Type | NodeKind::Aggregate)
            || owner.kind() == NodeKind::Pattern && tokens(owner).any(|(_, r)| &source[r] == b"{")
        {
            self.type_at = Some(owner.range().start);
            return;
        }
        let Some(body) = bindings(owner) else {
            return;
        };
        let scope = Scope::read(body, source);
        if body.kind() != NodeKind::Block || !scope.names.is_empty() || !scope.declared.is_empty() {
            let range = owner.range();
            self.scopes
                .truncate(self.scopes.partition_point(|(end, _)| *end > range.start));
            self.scopes.push((range.end, scope));
        }
    }

    /// A nested item cannot capture a local. The local still hides a value import at the declaration.
    pub(super) fn item(&mut self, item: SyntaxNode<'t>) {
        if self.enabled {
            let at = item.range().start;
            self.items
                .truncate(self.items.partition_point(|(n, _)| n.range().end > at));
            if let Some(&(outer, _)) = self.items.last()
                && module(item, item.source()).is_none()
                && tokens(outer).any(|(_, r)| &outer.source()[r] == b"fn")
            {
                let locals = Locals::scope(outer, at);
                let mut declared = BTreeSet::new();
                for &index in locals.visible() {
                    if let Some(local) = locals.get(index)
                        && matches!(local.kind, LocalKind::Parameter | LocalKind::Binding)
                    {
                        declared.insert((Space::Value, &outer.source()[local.name.clone()]));
                    }
                }
                if !declared.is_empty() {
                    self.scopes.truncate(self.scopes.partition_point(|(end, _)| *end > at));
                    let scope = Scope {
                        block: true,
                        inherits: true,
                        module: None,
                        names: BTreeMap::new(),
                        declared,
                    };
                    self.scopes.push((item.range().end, scope));
                }
            }
            self.items.push((item, None));
        }
    }

    /// Replace the first segment with the path bound by its module. Block imports can only hide it.
    pub(super) fn expand(&mut self, form: Form, at: usize, words: &mut Vec<&'t [u8]>) {
        let Some(&first) = words.first() else {
            return;
        };
        let space = if words.len() > 1 || form == Form::Path && self.type_at == Some(at) {
            Some(Space::Type)
        } else {
            (form != Form::Macro).then_some(Space::Value)
        };
        let mut parent = false;
        for (index, (end, scope)) in self.scopes.iter().enumerate().rev() {
            // `use super::*` reads the parent module, skipping any intervening block.
            if at >= *end || parent && scope.block {
                continue;
            }
            if let Some(path) = scope.names.get(first) {
                if scope.block {
                    return;
                }
                if form != Form::Macro
                    && words.len() == 1
                    && let Some((item, locals)) = self.items.iter_mut().rev().find(|(n, _)| n.range().contains(&at))
                    && locals.get_or_insert_with(|| Locals::of(*item)).at(at).is_some()
                {
                    return;
                }
                words.splice(..1, path.iter().copied());
                return;
            }
            if space.is_some_and(|s| scope.declared.contains(&(s, first))) {
                if form == Form::Path && space == Some(Space::Type) && scope.module.is_some() {
                    let modules = self.scopes[..=index].iter().filter_map(|(_, scope)| scope.module);
                    words.splice(..0, modules);
                }
                return;
            }
            if !scope.inherits {
                return;
            }
            parent |= !scope.block;
        }
    }

    /// Compare only aligned scopes on the path of an edit. The walk just entered `owner`.
    pub(crate) fn changed(&self, owner: SyntaxNode<'_>, prior: SyntaxNode<'_>) -> bool {
        if !self.enabled || !matches!(owner.kind(), NodeKind::File | NodeKind::Item) {
            return false;
        }
        match (bindings(owner), bindings(prior)) {
            (Some(_), Some(old)) => self
                .scopes
                .last()
                .is_none_or(|(_, current)| *current != Scope::read(old, prior.source())),
            (None, None) => false,
            _ => true,
        }
    }

    pub(crate) fn independent(child: SyntaxNode<'_>, owner: SyntaxNode<'_>, prior: SyntaxNode<'_>) -> bool {
        module(child, child.source()).is_some()
            && module(owner, owner.source()) == module(prior, prior.source())
            && !Scope::read(child, child.source()).inherits
    }
}
