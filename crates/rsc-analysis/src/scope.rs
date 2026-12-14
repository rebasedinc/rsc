//! Names and implementations for a closed module. Reject constructs that could add unseen candidates.

use std::collections::BTreeMap;

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use crate::sequence::{self, Parameter};
use crate::{
    Adjustments, Analysis, Base, Deref, File, Method, Owner, Receiver, Site, Slice, method_name,
    types::{Exports, TypeName},
};

#[derive(Debug, Default)]
pub(super) struct Scope<'a> {
    pub(super) types: Vec<(&'a str, TypeName<'a>)>,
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
    matches!(
        name,
        "get" | "first" | "front" | "last" | "back" | "len" | "is_empty" | "iter"
    )
}

pub(super) fn tokens(node: SyntaxNode<'_>) -> impl Iterator<Item = &[u8]> {
    node.tokens().filter_map(move |(kind, r)| match kind {
        Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_) => None,
        _ => Some(&node.source()[r]),
    })
}

// A local declaration or import named `std` invalidates the scope.
pub(super) fn standard_path<'a>(parts: &mut impl Iterator<Item = &'a [u8]>) -> Option<(&'a [u8], &'a [u8])> {
    let separator = [b":".as_slice(), b":"];
    if !parts.take(3).eq([b"std".as_slice(), b":", b":"]) {
        return None;
    }
    let module = parts.next()?;
    if !parts.take(2).eq(separator) {
        return None;
    }
    Some((module, parts.next()?))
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

pub(super) fn exports<'a, 'cfg>(
    files: &[File<'a>],
    active: &'cfg dyn Fn(SyntaxNode<'a>) -> Option<bool>,
) -> Option<Exports<'a, 'cfg>> {
    let mut exports = Exports::new(active);
    let root = files.first()?;
    let mut modules = vec![(root, root.input.tree.root(), vec!["crate"])];
    // A child file has exactly one earlier parent. A path needs one final slot for the imported name.
    while let Some((file, body, path)) = modules.pop() {
        for item in children(body, N::Item) {
            let mut names = words(item);
            match names.next() {
                Some("mod") if path.len() + 1 < crate::types::PATH_LIMIT => {
                    let mut child = path.clone();
                    child.push(names.next()?);
                    if let Some(&index) = file.links.get(&item.range().start) {
                        let source = files.get(index)?;
                        modules.push((source, source.input.tree.root(), child));
                    } else {
                        modules.push((file, item, child));
                    }
                }
                Some("use")
                    if children(item, N::Visibility).any(|visibility| {
                        visibility.text() == b"pub" || tokens(visibility).eq([b"pub".as_slice(), b"(", b"crate", b")"])
                    }) =>
                {
                    exports.record(&path, item)?
                }
                _ => {}
            }
        }
    }
    Some(exports)
}

pub(super) fn collect<'a>(
    root: SyntaxNode<'a>,
    analysis: &mut Analysis<'a>,
    exports: &Exports<'a, '_>,
    mut linked: BTreeMap<usize, usize>,
) -> Option<()> {
    // An impl inside a function or a constant still affects calls elsewhere in the crate.
    let mut impls = 0usize;
    let mut conditions = 0usize;
    for node in root.descendants() {
        match node.kind() {
            N::Attribute => match children(node, N::Path).next()?.text() {
                b"cfg" => conditions += 1,
                b"allow" | b"warn" | b"deny" | b"forbid" | b"expect" | b"path" => {}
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
            if kind == "use" {
                conditions = conditions.checked_sub(scope.import(item, exports)?)?;
                continue;
            }
            let name = words.next()?;
            if name == "std" {
                return None;
            }
            match kind {
                "fn" => functions.push(item),
                "mod" if item.text().ends_with(b"}") => modules.push(item),
                "mod" if item.text().ends_with(b";") => {
                    linked.remove(&item.range().start)?;
                }
                "type" if !generic(item) => {
                    scope
                        .types
                        .push((name, TypeName::Alias(children(item, N::Type).next()?)));
                }
                "struct" if !generic(item) => {
                    scope.types.push((name, TypeName::Struct(item.range().start)));
                }
                "trait" if !generic(item) => {
                    scope.traits.insert(name, declarations(item)?);
                }
                _ => return None,
            }
        }
        // Different conditional branches can bind the same name. Every branch must leave it unresolved.
        scope.types.sort_unstable_by_key(|&(name, _)| name);
        if scope.types.windows(2).any(|pair| {
            pair[0].0 == pair[1].0 && !matches!((pair[0].1, pair[1].1), (TypeName::Conditional, TypeName::Conditional))
        }) {
            return None;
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
    (impls == 0 && conditions == 0 && linked.is_empty()).then_some(())
}

#[derive(Clone, Copy)]
pub(super) struct Reference<'a> {
    pub(super) ty: Receiver<'a>,
    pub(super) exclusive: bool,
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
        let standard = standard_path(&mut path);
        if standard == Some((b"ops", b"Index")) && path.next() == Some(b"<") {
            // Index adds no candidate for these names and does not participate in autoderef.
            return Some(());
        }
        if standard == Some((b"ops", b"Deref")) && path.next().is_none() {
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

    pub(super) fn reference(&self, ty: SyntaxNode<'a>) -> Option<Reference<'a>> {
        if let Some(ty) = self.lower(ty).filter(|r| r.references > 0) {
            return Some(Reference { ty, exclusive: false });
        }
        // Exclude extensions before proving an exclusive reborrow, including a reference with a lifetime.
        if !self.traits.is_empty() || !ty.text().starts_with(b"&") || words(ty).next() != Some("mut") {
            return None;
        }
        let inner = self.lower(children(ty, N::Type).next()?)?;
        (inner.references == 0).then_some(Reference {
            ty: Receiver {
                base: inner.base,
                references: 1,
            },
            exclusive: true,
        })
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
        let mut constants = BTreeMap::new();
        for item in children(body, N::Item) {
            let Some((name, zero)) = sequence::constant(item) else {
                return;
            };
            constants.insert(name, zero);
        }
        let mut params = BTreeMap::new();
        for parameter in children(item, N::Parameter) {
            let Some(pattern) = children(parameter, N::Pattern).next() else {
                return;
            };
            if let Some(ty) = children(parameter, N::Type).next()
                && let Some((name, param)) = self.parameter(pattern, ty)
            {
                params.insert(name, param);
            }
        }
        let mut nonempty = std::collections::BTreeSet::new();
        let scope = analysis.scopes.len();
        for statement in children(body, N::Statement) {
            // A direct return on the empty path dominates subsequent statements. A fixed binding
            // keeps the slice length even when the function can change individual elements.
            let mut guard = tokens(statement);
            if guard.next() == Some(b"if")
                && let Some(name) = guard.next().and_then(ident)
                && let Some(Reference { ty, .. }) = params.get(name).and_then(Parameter::reference)
                && guard.eq([
                    b".".as_slice(),
                    b"is_empty",
                    b"(",
                    b")",
                    b"{",
                    b"return",
                    b"None",
                    b";",
                    b"}",
                ])
                && self.lookup(ty, "is_empty").is_some_and(|m| {
                    matches!(m.owner, Owner::Slice | Owner::VecDeque) && m.adjustments.overloaded.is_none()
                })
            {
                nonempty.insert(name);
            }
            let minimum = |name: &str, ty: Receiver<'_>| match ty.base {
                Base::Array(_, length) => length,
                _ => usize::from(nonempty.contains(name)),
            };
            for call in children(statement, N::Postfix) {
                let Some(receiver) = call.method_receiver() else {
                    continue;
                };
                // A following next() still leaves the inner iterator operation independently observable.
                let operation = if method_name(call) == Some("next") {
                    receiver
                } else {
                    call
                };
                if self.traits.is_empty() {
                    // A direct argument can carry an independent proposal inside the outer edit.
                    // Never cross into a block or closure that can hide the parameter.
                    for site in std::iter::once(operation).chain(operation.child_nodes().skip(1)) {
                        if let Some(iteration) = sequence::resolve(site, &params, &constants) {
                            let r = site.range();
                            analysis.iterations.insert((r.start, r.end), iteration);
                        }
                    }
                }
                if receiver.kind() == N::Path
                    && let Some(binding) = ident(receiver.text())
                    && let Some(Reference { ty, exclusive: false }) = params.get(binding).and_then(Parameter::reference)
                    && let Some(name) = method_name(call)
                    && let Some(selected) = self.lookup(ty, name)
                {
                    let r = call.range();
                    analysis.sites.insert(
                        (r.start, r.end),
                        Site {
                            scope,
                            selected,
                            minimum: minimum(binding, ty),
                        },
                    );
                }
                // A range followed by two method calls, such as a slice iterator and its first step.
                if let Some(index) = receiver.method_receiver()
                    && index.kind() == N::Postfix
                    && index.text().ends_with(b"]")
                    && let Some(path) = index.child_nodes().next().filter(|p| p.kind() == N::Path)
                    && let Some(binding) = ident(path.text())
                    && let Some(Reference { ty, exclusive }) = params.get(binding).and_then(Parameter::reference)
                    && ty.references == 1
                    && matches!(ty.base, Base::Slice(_) | Base::Array(..))
                    && children(index, N::Range).next().is_some()
                {
                    let r = index.range();
                    analysis.slices.insert(
                        (r.start, r.end),
                        Slice {
                            scope,
                            receiver: ty,
                            minimum: minimum(binding, ty),
                            mutable: exclusive,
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
        // A trait on the original type can win before unsizing or dereferencing to a slice.
        let (base, overloaded) = match receiver.base {
            Base::Array(element, _) => (Base::Slice(element), None),
            Base::Vec(element) => (Base::Slice(element), Some(Deref::Vec)),
            _ => {
                let &(base, implementation) = self.deref.get(&receiver.base)?;
                (base, Some(Deref::Local(implementation)))
            }
        };
        Some(Method {
            receiver,
            owner: self.candidate(Receiver { base, references: 1 }, name)?,
            adjustments: Adjustments {
                dereferences: n,
                overloaded,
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
            (Base::Slice(_), "get" | "first" | "last" | "len" | "is_empty" | "iter") => Some(Owner::Slice),
            (Base::Vec(_), "len" | "is_empty") => Some(Owner::Vec),
            (Base::VecDeque(_), "get" | "front" | "back" | "len" | "is_empty" | "iter") => Some(Owner::VecDeque),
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
