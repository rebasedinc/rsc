//! Lower simple parameter types through local aliases. A type spelling alone cannot select a method.

use std::{collections::BTreeMap, iter::Peekable};

use rsc_syntax::{Element, NodeKind as N, SyntaxNode};

use crate::scope::{Scope, ident, standard_path, tokens};

/// A type name borrows its declaration in the current module.
#[derive(Clone, Copy, Debug)]
pub(super) enum TypeName<'a> {
    Alias(SyntaxNode<'a>),
    Struct(usize),
    // The host has no active configuration for this binding. It can still hide a prelude name.
    Conditional,
    Vec,
    VecDeque,
}

impl TypeName<'_> {
    fn collection(module: &[u8], name: &[u8]) -> Option<Self> {
        match (module, name) {
            (b"vec", b"Vec") => Some(Self::Vec),
            (b"collections", b"VecDeque") => Some(Self::VecDeque),
            _ => None,
        }
    }
}

/// The type under the shared references, with lifetimes erased.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Base<'a> {
    /// A slice of this primitive element type.
    Slice(&'a str),
    /// An array with a literal length. Slice methods require an additional unsizing adjustment.
    Array(&'a str, usize),
    /// A standard vector with the default allocator. Its slice methods require Deref.
    Vec(&'a str),
    /// A standard deque of this primitive element type with the default allocator.
    VecDeque(&'a str),
    /// Physical start of the local structure declaration.
    Struct(usize),
}

/// A concrete receiver. The number of shared references affects candidate order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Receiver<'a> {
    /// Type after peeling shared references.
    pub base: Base<'a>,
    /// Number of shared references around the base.
    pub references: u8,
}

#[derive(Clone, Copy)]
enum Import<'a> {
    Path([&'a str; 3]),
    Conditional,
}

/// Public collection aliases of direct child modules, independent of declaration order.
#[derive(Default)]
pub(super) struct Exports<'a>(BTreeMap<(&'a str, &'a str), Import<'a>>);

impl<'a> Exports<'a> {
    pub(super) fn record(&mut self, module: &'a str, item: SyntaxNode<'a>) -> Option<()> {
        imports(item, |origin, alias| {
            match (self.0.insert((module, alias), origin), origin) {
                (None, _) | (Some(Import::Conditional), Import::Conditional) => Some(()),
                _ => None,
            }
        })?;
        Some(())
    }

    fn resolve(&self, mut origin: Import<'a>) -> Option<TypeName<'a>> {
        // Use the same expansion bound as local type aliases. A cycle never supplies a collection.
        for _ in 0..32 {
            match origin {
                Import::Conditional => return Some(TypeName::Conditional),
                Import::Path(["std", module, ty]) => return TypeName::collection(module.as_bytes(), ty.as_bytes()),
                Import::Path(["crate", module, ty]) => origin = *self.0.get(&(module, ty))?,
                Import::Path(_) => return None,
            }
        }
        None
    }
}

// The parser validates the use tree. Each supported leaf has exactly three path components.
// A group shares its prefix with each child. Each descent consumes one of the three slots.
fn import_path<'a>(
    parts: &mut Peekable<impl Iterator<Item = &'a [u8]>>,
    path: &mut [&'a str; 3],
    depth: usize,
    bind: &mut impl FnMut([&'a str; 3], &'a str) -> Option<()>,
) -> Option<()> {
    let part = ident(parts.next()?)?;
    path[depth] = part;
    if depth + 1 == path.len() {
        let name = if parts.next_if_eq(&b"as".as_slice()).is_some() {
            ident(parts.next()?)?
        } else {
            part
        };
        if matches!(name, "std" | "_") {
            return None;
        }
        return bind(*path, name);
    }
    if !parts.by_ref().take(2).eq([b":".as_slice(), b":"]) {
        return None;
    }
    if parts.next_if_eq(&b"{".as_slice()).is_none() {
        return import_path(parts, path, depth + 1, bind);
    }
    while parts.next_if_eq(&b"}".as_slice()).is_none() {
        import_path(parts, path, depth + 1, bind)?;
        if parts.next_if_eq(&b",".as_slice()).is_none() {
            return (parts.next()? == b"}").then_some(());
        }
    }
    Some(())
}

// Only direct imports of known collections can vary without introducing a trait.
// Return the number of cfg attributes accounted for on this item.
fn imports<'a>(item: SyntaxNode<'a>, mut bind: impl FnMut(Import<'a>, &'a str) -> Option<()>) -> Option<usize> {
    let conditions = item
        .child_nodes()
        .filter(|node| node.kind() == N::Attribute)
        .filter(|attr| {
            attr.child_nodes()
                .any(|child| child.kind() == N::Path && child.text() == b"cfg")
        })
        .count();
    let mut parts = tokens(item).peekable();
    parts.find(|&t| t == b"use")?;
    import_path(&mut parts, &mut [""; 3], 0, &mut |path, alias| {
        let origin = if conditions == 0 {
            Import::Path(path)
        } else {
            let ["std", module, ty] = path else { return None };
            TypeName::collection(module.as_bytes(), ty.as_bytes())?;
            Import::Conditional
        };
        bind(origin, alias)
    })?;
    parts.eq([b";".as_slice()]).then_some(conditions)
}

impl<'a> Scope<'a> {
    pub(super) fn import(&mut self, item: SyntaxNode<'a>, exports: &Exports<'a>) -> Option<usize> {
        imports(item, |origin, name| {
            self.types.push((name, exports.resolve(origin)?));
            Some(())
        })
    }

    pub(super) fn binding(&self, name: &str) -> Option<&TypeName<'a>> {
        let i = self.types.binary_search_by(|(key, _)| (*key).cmp(name)).ok()?;
        Some(&self.types[i].1)
    }

    pub(super) fn lower(&self, mut ty: SyntaxNode<'a>) -> Option<Receiver<'a>> {
        let mut references = 0;
        // Bound expansion even for a cycle or a long chain of flat aliases.
        for _ in 0..32 {
            let text = ty.text();
            if text.starts_with(b"&") {
                if ty.children().any(|e| match e {
                    Element::Token(_, r) => &ty.source()[r] == b"mut",
                    _ => false,
                }) {
                    return None;
                }
                references += 1;
                ty = ty.child_nodes().find(|c| c.kind() == N::Type)?;
                continue;
            }
            let mut parts = tokens(ty).peekable();
            let base = if text.starts_with(b"[") {
                let elem = parts.nth(1)?;
                let elem = self.primitive(elem)?;
                match parts.next()? {
                    b"]" if parts.next().is_none() => Base::Slice(elem),
                    b";" => {
                        // Accept only values representable on every supported target, including 16-bit usize.
                        let length = str::from_utf8(parts.next()?).ok()?.parse::<u16>().ok()?;
                        if !parts.eq([b"]".as_slice()]) {
                            return None;
                        }
                        Base::Array(elem, usize::from(length))
                    }
                    _ => return None,
                }
            } else {
                let binding = if parts.peek().copied() == Some(b"std") {
                    let (module, name) = standard_path(&mut parts)?;
                    TypeName::collection(module, name)?
                } else {
                    let name = ident(parts.next()?)?;
                    match self.binding(name) {
                        Some(&binding) => binding,
                        None if name == "Vec" && !self.traits.contains_key(name) => TypeName::Vec,
                        None => return None,
                    }
                };
                match (binding, parts.next()) {
                    (TypeName::Alias(alias), None) => {
                        ty = alias;
                        continue;
                    }
                    (TypeName::Struct(offset), None) => Base::Struct(offset),
                    (TypeName::Vec | TypeName::VecDeque, Some(b"<")) => {
                        let elem = self.primitive(parts.next()?)?;
                        if !parts.eq([b">".as_slice()]) {
                            return None;
                        }
                        if matches!(binding, TypeName::Vec) {
                            Base::Vec(elem)
                        } else {
                            Base::VecDeque(elem)
                        }
                    }
                    _ => return None,
                }
            };
            return Some(Receiver { base, references });
        }
        None
    }

    pub(super) fn primitive(&self, bytes: &'a [u8]) -> Option<&'a str> {
        let name = ident(bytes)?;
        if self.binding(name).is_some() || self.traits.contains_key(name) {
            return None;
        }
        match name {
            "bool" | "char" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64"
            | "u128" | "usize" | "f32" | "f64" => Some(name),
            _ => None,
        }
    }
}
