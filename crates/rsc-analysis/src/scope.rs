//! Names and implementations for a closed module. Reject constructs that could add unseen candidates.

use std::collections::BTreeMap;

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use crate::{Adjustments, Analysis, Base, Method, Owner, Receiver, Site, method_name};

#[derive(Debug, Default)]
pub(super) struct Scope<'a> {
    pub(super) structs: BTreeMap<&'a str, usize>,
    pub(super) aliases: BTreeMap<&'a str, SyntaxNode<'a>>,
    pub(super) traits: BTreeMap<&'a str, Vec<Declaration<'a>>>,
    inherent: BTreeMap<Base<'a>, BTreeMap<&'a str, Owner>>,
    extensions: BTreeMap<Receiver<'a>, BTreeMap<&'a str, Owner>>,
    deref: BTreeMap<Base<'a>, (Base<'a>, usize)>,
}

pub(super) fn ident(text: &[u8]) -> Option<&str> {
    let text = text.strip_prefix(b"r#").unwrap_or(text);
    if text.is_empty() || !text.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_') {
        return None;
    }
    str::from_utf8(text).ok()
}

// Outside the reviewed set, a missing inherent entry cannot rule out a higher-priority method.
pub(super) fn supported(name: &str) -> bool {
    matches!(name, "get" | "first" | "front" | "last" | "back" | "len" | "iter")
}

pub(super) fn tokens(node: SyntaxNode<'_>) -> impl Iterator<Item = &[u8]> {
    node.tokens().filter_map(move |(kind, r)| match kind {
        Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_) => None,
        _ => Some(&node.source()[r]),
    })
}

// Accept only the complete standard path. Scope collection rejects imports and a local `std`.
pub(super) fn standard_path<'a>(parts: &mut impl Iterator<Item = &'a [u8]>, module: &[u8], name: &[u8]) -> bool {
    let expected = [b"std".as_slice(), b":", b":", module, b":", b":", name];
    parts.take(expected.len()).eq(expected)
}

fn words(item: SyntaxNode<'_>) -> impl Iterator<Item = &str> {
    item.children().filter_map(move |child| match child {
        Element::Token(Kind::Keyword | Kind::Ident | Kind::RawIdent, span) => ident(&item.source()[span]),
        _ => None,
    })
}

fn children(item: SyntaxNode<'_>, kind: N) -> impl Iterator<Item = SyntaxNode<'_>> {
    item.child_nodes().filter(move |c| c.kind() == kind)
}

fn generic(item: SyntaxNode<'_>) -> bool {
    item.child_nodes().any(|c| matches!(c.kind(), N::Generics | N::Where))
}

pub(super) fn collect<'a>(root: SyntaxNode<'a>, analysis: &mut Analysis<'a>) -> Option<()> {
    // An impl inside a function or a constant still affects calls elsewhere in the crate.
    let mut impls = 0usize;
    for node in root.descendants() {
        match node.kind() {
            N::Attribute => match children(node, N::Path).next()?.text() {
                b"allow" | b"warn" | b"deny" | b"forbid" | b"expect" => {}
                _ => return None,
            },
            N::Item if words(node).next() == Some("impl") => impls += 1,
            _ => {}
        }
    }
    if root
        .descendants_pruned(|k| k == N::Attribute)
        .any(|n| n.kind() == N::TokenTree)
    {
        return None;
    }
    let mut modules = vec![root];
    while let Some(module) = modules.pop() {
        let mut scope = Scope::default();
        let mut implementations = Vec::new();
        let mut functions = Vec::new();
        for item in children(module, N::Item) {
            let mut words = words(item);
            let kind = words.next()?;
            if kind == "impl" {
                implementations.push(item);
                continue;
            }
            let name = words.next()?;
            if name == "std" {
                return None;
            }
            match kind {
                "fn" => functions.push(item),
                "mod" if item.text().ends_with(b"}") => modules.push(item),
                "type" if !generic(item) => {
                    scope.aliases.insert(name, children(item, N::Type).next()?);
                }
                "struct" if !generic(item) => {
                    scope.structs.insert(name, item.range().start);
                }
                "trait" if !generic(item) => {
                    scope.traits.insert(name, declarations(item)?);
                }
                _ => return None,
            }
        }
        // At most one entry per supported name and receiver. Collect a trait's methods only once.
        for item in implementations {
            impls = impls.checked_sub(1)?;
            scope.implementation(item)?;
        }
        for function in functions {
            scope.function(function, analysis);
        }
        analysis.scopes.push(scope);
    }
    (impls == 0).then_some(())
}

impl<'a> Scope<'a> {
    fn implementation(&mut self, item: SyntaxNode<'a>) -> Option<()> {
        if generic(item) {
            return None;
        }
        let implementation = item.range().start;
        let mut types = children(item, N::Type);
        let first = types.next()?;
        let Some(target) = types.next() else {
            let owner = self.lower(first)?;
            if owner.references != 0 || !matches!(owner.base, Base::Struct(_)) {
                return None;
            }
            for Declaration {
                name,
                shared,
                definition,
            } in declarations(item)?
            {
                if !shared {
                    return None;
                }
                let entry = Owner::Inherent {
                    implementation,
                    definition,
                };
                self.inherent.entry(owner.base).or_default().insert(name, entry);
            }
            return Some(());
        };
        let owner = self.lower(target)?;
        let mut path = tokens(first);
        if standard_path(&mut path, b"ops", b"Index") && path.next() == Some(b"<") {
            // Index adds no candidate for these names and does not participate in autoderef.
            return Some(());
        }
        let mut path = tokens(first);
        if standard_path(&mut path, b"ops", b"Deref") && path.next().is_none() {
            let output = children(item, N::Item).find(|c| words(*c).eq(["type", "Target"]))?;
            let output = self.lower(children(output, N::Type).next()?)?;
            if owner.references != 0 || output.references != 0 || !matches!(output.base, Base::Slice(_)) {
                return None;
            }
            self.deref.insert(owner.base, (output.base, implementation));
        } else {
            let methods = self.traits.get(ident(first.text())?)?;
            for &Declaration {
                name,
                shared,
                definition,
            } in methods
            {
                let mut receiver = owner;
                receiver.references += u8::from(shared);
                if receiver.references == 0 {
                    return None;
                }
                let entry = Owner::Trait {
                    implementation,
                    definition,
                };
                if self
                    .extensions
                    .entry(receiver)
                    .or_default()
                    .insert(name, entry)
                    .is_some()
                {
                    return None;
                }
            }
        }
        Some(())
    }

    fn function(&self, item: SyntaxNode<'a>, analysis: &mut Analysis<'a>) {
        // Only lifetime parameters can leave all type names and trait candidates unchanged.
        if children(item, N::Where).next().is_some()
            || children(item, N::Generics).any(|g| {
                g.tokens()
                    .any(|(k, _)| !matches!(k, Kind::Punct(b'<' | b'>' | b',') | Kind::Whitespace | Kind::Lifetime))
            })
        {
            return;
        }
        let Some(body) = children(item, N::Block).next() else {
            return;
        };
        if children(body, N::Item).next().is_some() {
            return;
        }
        let mut params = BTreeMap::new();
        for parameter in children(item, N::Parameter) {
            let Some(pattern) = children(parameter, N::Pattern).next() else {
                return;
            };
            if let Some(name) = ident(pattern.text())
                && let Some(ty) = children(parameter, N::Type).next().and_then(|t| self.lower(t))
                && ty.references > 0
            {
                params.insert(name, ty);
            }
        }
        for statement in children(body, N::Statement) {
            for call in children(statement, N::Postfix) {
                if let Some(receiver) = call.method_receiver()
                    && receiver.kind() == N::Path
                    && let Some(ty) = ident(receiver.text()).and_then(|name| params.get(name))
                    && let Some(name) = method_name(call)
                    && let Some(selected) = self.lookup(*ty, name)
                {
                    let r = call.range();
                    analysis.sites.insert(
                        (r.start, r.end),
                        Site {
                            scope: analysis.scopes.len(),
                            selected,
                        },
                    );
                }
            }
            // A binding can shadow a parameter from this point onwards.
            if children(statement, N::Pattern).any(|p| p.text() != b"_") {
                break;
            }
        }
    }

    pub(super) fn lookup(&self, receiver: Receiver<'a>, name: &str) -> Option<Method<'a>> {
        if !supported(name) {
            return None;
        }
        // Try the receiver and its shared borrow, then peel shared references.
        // Borrowing a peeled reference would repeat a type already tested.
        let n = receiver.references;
        for references in [n, n + 1].into_iter().chain((1..n).rev()) {
            let candidate = Receiver { references, ..receiver };
            if let Some(owner) = self.candidate(candidate, name) {
                return Some(Method {
                    receiver,
                    owner,
                    adjustments: Adjustments {
                        dereferences: n + 1 - references,
                        overloaded: None,
                    },
                });
            }
        }
        // Only a single overloaded dereference to a slice is supported.
        let &(base, implementation) = self.deref.get(&receiver.base)?;
        Some(Method {
            receiver,
            owner: self.candidate(Receiver { base, references: 1 }, name)?,
            adjustments: Adjustments {
                dereferences: n,
                overloaded: Some(implementation),
            },
        })
    }

    fn candidate(&self, receiver: Receiver<'a>, name: &str) -> Option<Owner> {
        // At equal receiver type an inherent method wins over an in-scope trait.
        if receiver.references == 1
            && let Some(owner) = self.inherent(receiver.base, name)
        {
            return Some(owner);
        }
        self.extensions.get(&receiver)?.get(name).copied()
    }

    fn inherent(&self, base: Base<'a>, name: &str) -> Option<Owner> {
        match (base, name) {
            (Base::Slice(_), "get" | "first" | "last" | "len" | "iter") => Some(Owner::Slice),
            (Base::VecDeque(_), "get" | "front" | "back" | "len" | "iter") => Some(Owner::VecDeque),
            (Base::Struct(_), _) => self.inherent.get(&base)?.get(name).copied(),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Declaration<'a> {
    name: &'a str,
    shared: bool,
    definition: usize,
}

fn declarations(item: SyntaxNode<'_>) -> Option<Vec<Declaration<'_>>> {
    let mut methods = Vec::new();
    for method in children(item, N::Item) {
        let mut parts = words(method);
        if parts.next()? != "fn" {
            return None;
        }
        let name = parts.next()?;
        if !supported(name) {
            continue;
        }
        if generic(method) {
            return None;
        }
        let mut receiver = tokens(children(method, N::Parameter).next()?);
        let shared = match (receiver.next()?, receiver.next(), receiver.next()) {
            (b"self", None, None) => false,
            (b"&", Some(b"self"), None) => true,
            _ => return None,
        };
        methods.push(Declaration {
            name,
            shared,
            definition: method.range().start,
        });
    }
    Some(methods)
}
